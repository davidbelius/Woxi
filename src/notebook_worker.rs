//! A notebook host listens on an ephemeral loopback port, then starts one
//! worker for the lifetime of a kernel. Each UTF-8 JSON line is one cell.
//! No notebook code is passed through the shell or mixed with process output.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::path::Path;

use serde::Deserialize;
use serde_json::{Value, json};
use woxi::functions::graphics::{self, ManipulateControl, ManipulateSpec};

#[derive(Deserialize)]
struct Request {
  id: String,
  #[serde(flatten)]
  action: Action,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Action {
  Cell {
    code: String,
    #[serde(rename = "controlOwner")]
    control_owner: Option<String>,
    #[serde(flatten)]
    paths: Paths,
  },
  Update {
    widget: String,
    values: Vec<f64>,
  },
}

#[derive(Clone, Deserialize)]
struct Paths {
  directory: Option<String>,
  #[serde(rename = "workingDirectory")]
  working_directory: Option<String>,
}

fn set_paths(paths: &Paths, base: &mut Option<String>) -> Result<(), String> {
  // A notebook can override its working directory. Establish that base
  // on a switch, leaving SetDirectory in effect between its own cells.
  let directory = paths
    .working_directory
    .as_ref()
    .or(paths.directory.as_ref());
  if directory != base.as_ref() {
    if let Some(dir) = directory
      && (!Path::new(dir).is_absolute() || !Path::new(dir).is_dir())
    {
      return Err("Invalid notebook working directory".into());
    }
    while woxi::vfs::pop_dir().is_some() {}
    if let Some(dir) = directory {
      woxi::vfs::push_dir(dir.clone());
    }
    *base = directory.cloned();
  }
  woxi::set_notebook_directory(paths.directory.clone());
  Ok(())
}

struct Widget {
  owner: String,
  paths: Paths,
  spec: ManipulateSpec,
}

fn value_output(output: woxi::InterpretResult) -> Value {
  if let Some(svg) = output.graphics {
    json!({"kind": "svg", "data": svg})
  } else {
    let text = if output.result == "\0" {
      String::new()
    } else {
      output.result
    };
    json!({"kind": "text", "data": text})
  }
}

// The expression stays in the worker. The UI can send only positions for
// the controls declared by the expression, never replacement source code.
fn render(
  spec: &ManipulateSpec,
  values: Option<&[f64]>,
) -> Result<Value, String> {
  let mut bindings = graphics::manipulate_initial_bindings(spec);
  if let Some(values) = values {
    if values.len() != spec.controls.len() {
      return Err("Wrong number of control values".into());
    }
    for ((control, value), binding) in
      spec.controls.iter().zip(values).zip(&mut bindings)
    {
      binding.1 = match control {
        ManipulateControl::Continuous {
          min,
          max,
          is_real,
          unit,
          ..
        } => {
          if !(*min..=*max).contains(value) {
            return Err("Slider value out of range".into());
          }
          graphics::continuous_binding_code(*value, *is_real, *unit)
        }
        ManipulateControl::Discrete { values, .. } => {
          // A choice is an index. The original Wolfram expression, including
          // any parsing or quoting it needed, stays entirely in the worker.
          if *value < 0.0 || value.fract() != 0.0 {
            return Err("Invalid choice index".into());
          }
          values
            .get(*value as usize)
            .ok_or("Choice out of range")?
            .clone()
        }
        _ => return Err("Unsupported control".into()),
      };
    }
  }
  let code = graphics::manipulate_block_code(&spec.body_code, &bindings);
  woxi::with_manipulate_frame(|| woxi::interpret_with_stdout(&code))
    .map(value_output)
    .map_err(|error| error.to_string())
}

fn controls(spec: &ManipulateSpec) -> Option<Vec<Value>> {
  if spec.controls.is_empty()
    || !spec.displays.is_empty()
    || !spec.dynamic_bounds.is_empty()
    || !spec.dynamic_values.is_empty()
    || !spec.dynamic_labels.is_empty()
  {
    return None;
  }
  spec
    .controls
    .iter()
    .map(|c| match c {
      ManipulateControl::Continuous {
        min,
        max,
        label,
        initial,
        step,
        reversed,
        ..
      } if min.is_finite() && max.is_finite() && min < max => {
        Some(json!({"label": label, "min": min, "max": max, "step": step,
          "initial": initial, "reversed": reversed}))
      }
      ManipulateControl::Discrete {
        values,
        value_labels,
        initial_index,
        initial_overflow: None,
        label,
        ..
      } if *initial_index < values.len()
        && values.len() == value_labels.len()
        && value_labels.iter().all(|text| !text.is_empty()) => {
        Some(json!({"label": label, "initial": initial_index, "choices": value_labels}))
      }
      _ => None,
    })
    .collect()
}

#[derive(Default)]
struct Session {
  line: i128,
  base: Option<String>,
  widgets: HashMap<String, Widget>,
}

impl Session {
  fn evaluate(&mut self, id: &str, action: Action) -> Result<Value, String> {
    let (code, control_owner, paths) = match action {
      Action::Update { widget, values } => {
        let widget = self
          .widgets
          .get(&widget)
          .ok_or("Control expired. Evaluate the cell again.")?;
        set_paths(&widget.paths, &mut self.base)?;
        return Ok(
          json!({"id":id, "frame": render(&widget.spec,Some(&values))?}),
        );
      }
      Action::Cell {
        code,
        control_owner,
        paths,
      } => (code, control_owner, paths),
    };
    set_paths(&paths, &mut self.base)?;
    if let Some(owner) = &control_owner {
      self.widgets.retain(|_, w| &w.owner != owner);
    }
    self.line += 1;
    let mut outputs = vec![];
    for result in crate::evaluate_cell(self.line, &code) {
      let output = match result {
        Ok(output) => output,
        Err(woxi::InterpreterError::EmptyInput) => continue,
        Err(error) => return Err(error.to_string()),
      };
      if !output.stdout.is_empty() {
        outputs.push(json!({"kind": "print", "data": output.stdout}));
      }
      for warning in &output.warnings {
        outputs.push(json!({"kind": "message", "data": warning}));
      }
      // Null and a trailing semicolon suppress the value, but not Print
      // or messages generated by the statement.
      if output.result != "\0" {
        if let Some(owner) = &control_owner
          && let Some(spec) = output
            .expr
            .as_ref()
            .and_then(graphics::extract_manipulate_spec)
          && let Some(controls) = controls(&spec)
        {
          let key = format!("{id}:{}", outputs.len());
          let initial = render(&spec, None)?;
          outputs.push(json!({"kind": "manipulate", "data": {"widget":key, "controls": controls, "initial":initial}}));
          self.widgets.insert(
            key,
            Widget {
              owner: owner.clone(),
              paths: paths.clone(),
              spec,
            },
          );
        } else {
          outputs.push(value_output(output));
        }
      }
    }
    Ok(json!({"id": id, "outputs": outputs}))
  }
}

fn send(stream: &mut TcpStream, message: &Value) -> std::io::Result<()> {
  let mut data = serde_json::to_vec(message)?;
  data.push(b'\n');
  stream.write_all(&data)
}

pub(super) fn run(port: u16, session: &str) -> std::io::Result<()> {
  let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
  send(&mut stream, &json!({"session": session}))?;
  woxi::set_quiet_print(true);
  woxi::set_capture_messages_only(true);
  let mut state = Session::default();
  for frame in BufReader::new(stream.try_clone()?).lines() {
    let reply = match serde_json::from_str::<Request>(&frame?) {
      Ok(request) => state
        .evaluate(&request.id, request.action)
        .unwrap_or_else(|error| json!({"id":request.id, "error":error})),
      Err(error) => json!({"error": error.to_string()}),
    };
    send(&mut stream, &reply)?;
  }
  Ok(())
}
