//! Native child processes owned by one evaluator session. Handles only
//! resolve to children we started, never to an arbitrary operating-system PID.
use super::*;
use std::cell::Cell;
use std::process::Child;

struct Process {
  child: Child,
  streams: HashMap<String, Expr>,
}

impl Process {
  fn connection(&mut self, channel: &str) -> Option<Expr> {
    if let Some(stream) = self.streams.get(channel) {
      return Some(stream.clone());
    }
    let (head, kind) = match channel {
      "StandardInput" => (
        "OutputStream",
        StreamKind::CommandSink(std::rc::Rc::new(RefCell::new(
          CommandSinkState {
            child: None,
            stdin: Some(self.child.stdin.take()?),
          },
        ))),
      ),
      "StandardOutput" | "StandardError" => {
        let reader: Box<dyn PipeReader> = if channel == "StandardOutput" {
          Box::new(std::io::BufReader::new(self.child.stdout.take()?))
        } else {
          Box::new(std::io::BufReader::new(self.child.stderr.take()?))
        };
        (
          "InputStream",
          StreamKind::Command(std::rc::Rc::new(RefCell::new(
            CommandStreamState {
              child: None,
              reader: Some(reader),
              lines: None,
              buffer: Vec::new(),
              eof: false,
            },
          ))),
        )
      }
      _ => return None,
    };
    let name = format!("process-{}-{channel}", self.child.id());
    let id = register_stream(name.clone(), kind);
    let stream = call(head, vec![str_expr(&name), Expr::Integer(id as i128)]);
    self.streams.insert(channel.to_string(), stream.clone());
    Some(stream)
  }

  fn running(&mut self) -> bool {
    matches!(self.child.try_wait(), Ok(None))
  }

  fn stop(&mut self) {
    if self.running() {
      let _ = self.child.kill();
      let _ = self.child.wait();
    }
  }
}

impl Drop for Process {
  fn drop(&mut self) {
    self.stop();
  }
}

thread_local! {
  static PROCESSES: RefCell<HashMap<i128, Process>> = RefCell::new(HashMap::new());
  static NEXT_UID: Cell<i128> = const { Cell::new(0) };
}

pub(crate) fn clear() {
  PROCESSES.with(|processes| {
    let mut processes = processes.borrow_mut();
    STREAM_REGISTRY.with(|registry| {
      let mut registry = registry.borrow_mut();
      for p in processes.values() {
        for id in p.streams.values().filter_map(io_stream_id) {
          registry.remove(&id);
        }
      }
    });
    processes.clear();
  });
}

pub(super) fn register(child: Child, program: &std::ffi::OsStr) -> Expr {
  let uid = NEXT_UID.with(|next| next.replace(next.get() + 1));
  let pid = child.id();
  let program = std::path::Path::new(program);
  let path = if program.components().count() == 1 {
    std::env::var_os("PATH")
      .and_then(|paths| {
        std::env::split_paths(&paths)
          .map(|dir| dir.join(program))
          .find(|candidate| candidate.is_file())
      })
      .unwrap_or_else(|| program.to_path_buf())
  } else {
    program.to_path_buf()
  };
  let user = std::env::var("USER")
    .or_else(|_| std::env::var("USERNAME"))
    .unwrap_or_default();
  PROCESSES.with(|processes| {
    processes.borrow_mut().insert(
      uid,
      Process {
        child,
        streams: HashMap::new(),
      },
    );
  });
  let start = crate::evaluator::evaluate_expr_to_expr(&id_expr("Now"))
    .unwrap_or_else(|_| id_expr("Missing"));
  call1(
    "ProcessObject",
    Expr::Association(vec![
      (str_expr("ManagedProcess"), bool_expr(true)),
      (str_expr("UID"), Expr::Integer(uid)),
      (str_expr("PID"), Expr::Integer(pid.into())),
      (str_expr("PPID"), Expr::Integer(std::process::id().into())),
      (
        str_expr("Program"),
        str_expr(&program.file_name().unwrap_or_default().to_string_lossy()),
      ),
      (str_expr("Path"), str_expr(&path.to_string_lossy())),
      (str_expr("User"), str_expr(&user)),
      (str_expr("StartTime"), start),
    ]),
  )
}

fn identity(object: &Expr) -> Option<(i128, i128)> {
  let Expr::FunctionCall { name, args } = object else {
    return None;
  };
  if name != "ProcessObject" {
    return None;
  }
  let [Expr::Association(entries)] = args.as_slice() else {
    return None;
  };
  let integer = |field: &str| {
    entries.iter().find_map(|(key, value)| match (key, value) {
      (Expr::String(k), Expr::Integer(n)) if k == field => Some(*n),
      _ => None,
    })
  };
  Some((integer("UID")?, integer("PID")?))
}

pub(super) fn dispatch(name: &str, args: &[Expr]) -> Expr {
  let fallback = || unevaluated(name, args);
  let Some((uid, pid)) = identity(&args[0]) else {
    return fallback();
  };
  PROCESSES.with(|processes| {
    let mut processes = processes.borrow_mut();
    let Some(process) = processes
      .get_mut(&uid)
      .filter(|p| i128::from(p.child.id()) == pid)
    else {
      return fallback();
    };
    match (name, &args[1..]) {
      ("ProcessConnection", [Expr::String(channel)]) => {
        process.connection(channel).unwrap_or_else(fallback)
      }
      ("ProcessInformation", requested) => {
        let code = process
          .child
          .try_wait()
          .ok()
          .flatten()
          .and_then(|s| s.code())
          .map_or_else(|| id_expr("None"), |n| Expr::Integer(n.into()));
        match requested {
          [] => Expr::Association(vec![(str_expr("ExitCode"), code)]),
          [Expr::String(prop)] if prop == "ExitCode" => code,
          _ => fallback(),
        }
      }
      ("KillProcess", []) => {
        process.stop();
        null_expr()
      }
      ("ProcessStatus", requested) => {
        let status = if process.running() {
          "Running"
        } else {
          "Finished"
        };
        match requested {
          [] => str_expr(status),
          [other] => bool_expr(matches!(other, Expr::String(s) if s == status)),
          _ => fallback(),
        }
      }
      _ => fallback(),
    }
  })
}
