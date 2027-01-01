//! Session tasks run on the evaluator thread, so a callback sees the
//! submitting session's definitions. The registry is never borrowed across
//! evaluation: callbacks may cancel a timer or schedule its successor.

use super::*;
use std::cell::{Cell, RefCell};
use std::time::Duration;
use web_time::Instant;

thread_local! {
  static TASKS: RefCell<Vec<Task>> = const { RefCell::new(Vec::new()) };
  static PUMPING: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn clear() {
  TASKS.with_borrow_mut(Vec::clear);
}

#[derive(PartialEq)]
enum State {
  Running,
  Suspended,
  Finished,
}

struct Task {
  id: String,
  object: Expr,
  body: Expr,
  interval: Duration,
  next: Instant,
  remaining: Option<usize>,
  auto_remove: bool,
  state: State,
}

fn schedule(spec: &Expr) -> Option<(Duration, Option<usize>)> {
  let (interval, count) = match spec {
    Expr::List(items) => match items.as_slice() {
      [delay] => (delay, Some(1)),
      [delay, Expr::Integer(n)] if *n > 0 => {
        (delay, Some(usize::try_from(*n).ok()?))
      }
      [delay, Expr::Identifier(sym)] if sym == "Infinity" => (delay, None),
      _ => return None,
    },
    delay => (delay, None),
  };
  let magnitude;
  let seconds = if matches!(interval, Expr::FunctionCall {name,..} if name == "Quantity")
  {
    magnitude = crate::functions::quantity_ast::quantity_magnitude_ast(&[
      interval.clone(),
      str_expr("Seconds"),
    ])
    .ok()?;
    &magnitude
  } else {
    interval
  };
  let seconds = crate::functions::math_ast::try_eval_to_f64(seconds)?;
  let d = Duration::try_from_secs_f64(seconds).ok()?;
  if d.is_zero() && count.is_none() {
    return None;
  }
  Some((d, count))
}

fn submit(args: &[Expr]) -> Result<Expr, InterpreterError> {
  let (body, interval, remaining, kind) =
    if let Expr::FunctionCall { name, args: inner } = &args[0]
      && name == "ScheduledTask"
      && inner.len() == 2
    {
      let spec = evaluate_expr_to_expr(&inner[1])?;
      let Some((interval, count)) = schedule(&spec) else {
        return Ok(fail_expr());
      };
      (&inner[0], interval, count, "Scheduled")
    } else {
      (&args[0], Duration::ZERO, Some(1), "Asynchronous")
    };
  let Some(next) = Instant::now().checked_add(interval) else {
    return Ok(fail_expr());
  };
  let Expr::String(ref id) = evaluate_function_call_ast("CreateUUID", &[])?
  else {
    return Ok(fail_expr());
  };
  let auto_remove = !matches!(crate::functions::graphics::option_value(&args[1..], "AutoRemove"),
    Some(Expr::Identifier(name)) if name=="False");
  let object = call1(
    "TaskObject",
    Expr::Association(vec![
      (str_expr("TaskUUID"), str_expr(id)),
      (str_expr("TaskEnvironment"), str_expr("Session")),
      (str_expr("TaskType"), str_expr(kind)),
      (
        str_expr("EvaluationExpression"),
        call1("HoldForm", body.clone()),
      ),
      (str_expr("AutoRemove"), bool_expr(auto_remove)),
    ]),
  );
  TASKS.with_borrow_mut(|tasks| {
    tasks.push(Task {
      id: id.clone(),
      object: object.clone(),
      body: body.clone(),
      interval,
      next,
      remaining,
      auto_remove,
      state: State::Running,
    });
  });
  Ok(object)
}

fn fields(object: &Expr) -> Option<&[(Expr, Expr)]> {
  if let Expr::FunctionCall { name, args } = object
    && name == "TaskObject"
    && let [Expr::Association(pairs)] = args.as_slice()
  {
    Some(pairs)
  } else {
    None
  }
}

fn field<'a>(object: &'a Expr, key: &str) -> Option<&'a Expr> {
  fields(object)?
    .iter()
    .find_map(|(k, v)| matches!(k,Expr::String(s) if s==key).then_some(v))
}

fn uuid(object: &Expr) -> Option<&str> {
  match field(object, "TaskUUID")? {
    Expr::String(s) => Some(s),
    _ => None,
  }
}

pub(crate) fn property(object: &Expr, name: &str) -> Expr {
  let state = uuid(object).and_then(|id| {
    TASKS.with_borrow(|tasks| {
      tasks.iter().find(|t| t.id == id).map(|t| match t.state {
        State::Running => "Running",
        State::Suspended => "Suspended",
        State::Finished => "Finished",
      })
    })
  });
  if name == "TaskStatus" {
    return str_expr(state.unwrap_or("Removed"));
  }
  if state.is_none() {
    return call1("Missing", str_expr("NotAvailable"));
  }
  field(object, name).cloned().unwrap_or_else(|| {
    call("Missing", vec![str_expr("UnknownProperty"), str_expr(name)])
  })
}

pub(crate) fn dispatch(
  name: &str,
  args: &[Expr],
) -> Result<Expr, InterpreterError> {
  match (name, args) {
    ("SessionSubmit", [_, ..]) => return submit(args),
    ("Tasks", []) => {
      return Ok(TASKS.with_borrow(|tasks| {
        Expr::List(
          tasks
            .iter()
            .map(|t| t.object.clone())
            .collect::<Vec<_>>()
            .into(),
        )
      }));
    }
    ("TaskExecute" | "TaskResume" | "TaskSuspend" | "TaskRemove", [object]) => {
      let Some(id) = uuid(object) else {
        return Ok(unevaluated(name, args));
      };
      let result = TASKS.with_borrow_mut(|tasks| {
        let index = tasks.iter().position(|t| t.id == id)?;
        let task = &mut tasks[index];
        match name {
          "TaskRemove" => {
            tasks.remove(index);
          }
          "TaskExecute" => return Some(Some(task.body.clone())),
          "TaskSuspend" => task.state = State::Suspended,
          "TaskResume" => {
            task.next = Instant::now().checked_add(task.interval)?;
            task.state = State::Running;
          }
          _ => unreachable!(),
        }
        Some(None)
      });
      let Some(body) = result else {
        crate::emit_message(&format!(
          "{name}::timnf: The task {id} cannot be found."
        ));
        return Ok(fail_expr());
      };
      if let Some(body) = body {
        evaluate_expr_to_expr(&body)?;
      }
      return Ok(object.clone());
    }
    _ => {}
  }
  Ok(unevaluated(name, args))
}

pub(crate) fn next_deadline() -> Option<Instant> {
  if PUMPING.get() {
    return None;
  }
  TASKS.with_borrow(|tasks| {
    tasks
      .iter()
      .filter(|t| t.state == State::Running)
      .map(|t| t.next)
      .min()
  })
}

/// Give each due task one turn. A timer created by a callback runs on a
/// later turn, even when its interval is zero.
pub(crate) fn pump() -> Result<(), InterpreterError> {
  if next_deadline().is_none_or(|at| at > Instant::now()) {
    return Ok(());
  }
  struct Reset;
  impl Drop for Reset {
    fn drop(&mut self) {
      PUMPING.set(false);
    }
  }
  PUMPING.set(true);
  let _reset = Reset;
  let now = Instant::now();
  let mut due = TASKS.with_borrow(|tasks| {
    tasks
      .iter()
      .filter(|t| t.state == State::Running && t.next <= now)
      .map(|t| (t.next, t.id.clone()))
      .collect::<Vec<_>>()
  });
  due.sort_by_key(|(at, _)| *at);
  for (at, id) in due {
    check_limits()?;
    let body = TASKS.with_borrow(|tasks| {
      tasks
        .iter()
        .find(|t| t.id == id && t.state == State::Running && t.next == at)
        .map(|t| t.body.clone())
    });
    let Some(body) = body else {
      continue;
    };
    let result = evaluate_expr_to_expr(&body);
    TASKS.with_borrow_mut(|tasks| {
      let Some(index) = tasks.iter().position(|t| t.id == id) else {
        return;
      };
      let t = &mut tasks[index];
      if let Some(n) = t.remaining.as_mut() {
        *n = n.saturating_sub(1);
      }
      if t.remaining == Some(0) || result.is_err() {
        if t.auto_remove {
          tasks.remove(index);
        } else {
          t.state = State::Finished;
        }
      } else if t.next == at {
        // Skip missed intervals if a callback took longer than its period.
        t.next = at
          .checked_add(t.interval)
          .unwrap_or(now)
          .max(Instant::now());
      }
    });
    result?;
  }
  Ok(())
}

/// Wake for timers during a long Pause. Delegate each sleep to the ordinary
/// resource-limit-aware pause so TimeConstrained still interrupts it.
pub(crate) fn pause(secs: f64) -> Result<(), InterpreterError> {
  let Some(end) = Duration::try_from_secs_f64(secs)
    .ok()
    .and_then(|d| Instant::now().checked_add(d))
  else {
    return Err(InterpreterError::EvaluationError(
      "Invalid pause duration".to_string(),
    ));
  };
  loop {
    let now = Instant::now();
    if now >= end {
      break;
    }
    let until = next_deadline().map_or(end, |at| end.min(at));
    pause_seconds(until.saturating_duration_since(now).as_secs_f64())?;
    pump()?;
  }
  Ok(())
}
