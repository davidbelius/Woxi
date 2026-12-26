//! Mutable collections are session values. A call through another variable
//! or a reference stored inside a collection sees the same mutations.
use super::*;
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

type Handle = Rc<RefCell<Collection>>;

thread_local! {
  static OBJECTS: RefCell<FxHashMap<i128, Handle>> = RefCell::new(FxHashMap::default());
}

pub(crate) fn clear() {
  OBJECTS.with_borrow_mut(|objects| objects.clear());
}

#[derive(Default)]
struct Table {
  // Key expressions are preserved for Keys, Elements and Normal.
  entries: Vec<(Expr, Expr)>,
  indices: FxHashMap<String, usize>,
}

impl Table {
  // Mutable objects display their current contents. Index their underlying
  // handles instead, including when they occur inside a composite key.
  fn key(expr: &Expr) -> String {
    crate::functions::expr_form::render_full_form(expr)
      + &crate::syntax::graphics_identity_suffix(expr)
  }

  fn index(&self, k: &Expr) -> Option<usize> {
    self.indices.get(&Self::key(k)).copied()
  }

  fn insert(&mut self, k: &Expr, v: &Expr) -> bool {
    let key = Self::key(k);
    if let Some(&i) = self.indices.get(&key) {
      let entry = &mut self.entries[i].1;
      if crate::functions::boolean_ast::same_q_pair(entry, v) {
        return false;
      }
      *entry = v.clone();
    } else {
      self.indices.insert(key, self.entries.len());
      self.entries.push((k.clone(), v.clone()));
    }
    true
  }

  fn remove(&mut self, k: &Expr) -> bool {
    let Some(i) = self.indices.remove(&Self::key(k)) else {
      return false;
    };
    self.entries.swap_remove(i);
    if let Some((last, _)) = self.entries.get(i) {
      self.indices.insert(Self::key(last), i);
    }
    true
  }

  fn keys(&self) -> Expr {
    list(self.entries.iter().map(|(k, _)| k.clone()))
  }
}

fn list(items: impl Iterator<Item = Expr>) -> Expr {
  Expr::List(items.collect::<Vec<_>>().into())
}

enum Collection {
  Set(Table),
  Map(Table),
  Array(Vec<Expr>),
}

impl Collection {
  fn new(name: &str, initial: Option<&Expr>) -> Option<Self> {
    match (name, initial) {
      ("HashSet", None) => Some(Self::Set(Table::default())),
      ("HashSet", Some(Expr::List(items))) => {
        let mut set = Table::default();
        for key in items {
          set.insert(key, &null_expr());
        }
        Some(Self::Set(set))
      }
      ("HashTable", None) => Some(Self::Map(Table::default())),
      ("HashTable", Some(Expr::Association(items))) => {
        let mut map = Table::default();
        for (k, v) in items {
          map.insert(k, v);
        }
        Some(Self::Map(map))
      }
      ("DynamicArray", None) => Some(Self::Array(vec![])),
      ("DynamicArray", Some(Expr::List(items))) => {
        Some(Self::Array(items.to_vec()))
      }
      _ => None,
    }
  }

  fn kind(&self) -> &'static str {
    match self {
      Self::Set(_) => "HashSet",
      Self::Map(_) => "HashTable",
      Self::Array(_) => "DynamicArray",
    }
  }

  fn normal(&self) -> Expr {
    match self {
      Self::Set(table) => table.keys(),
      Self::Map(table) => Expr::Association(table.entries.clone()),
      Self::Array(items) => Expr::List(items.clone().into()),
    }
  }

  fn operation(
    &mut self,
    object: &Expr,
    method: &str,
    args: &[Expr],
  ) -> Option<Expr> {
    let len = match &*self {
      Self::Set(t) | Self::Map(t) => t.entries.len(),
      Self::Array(a) => a.len(),
    };
    match (self, method, args) {
      (_, "Length", []) => Some(Expr::Integer(len as i128)),
      (_, "EmptyQ", []) => Some(bool_expr(len == 0)),
      (Self::Set(s), "MemberQ", [key]) => {
        Some(bool_expr(s.index(key).is_some()))
      }
      (Self::Set(s), "Insert", [key]) => {
        Some(bool_expr(s.insert(key, &null_expr())))
      }
      (Self::Set(s), "Remove", [key]) => Some(bool_expr(s.remove(key))),
      (Self::Set(s), "Elements", []) | (Self::Map(s), "Keys", []) => {
        Some(s.keys())
      }
      (Self::Map(t), "Values", []) => {
        Some(list(t.entries.iter().map(|(_, v)| v.clone())))
      }
      (
        Self::Map(t),
        "Insert",
        [
          Expr::Rule {
            pattern,
            replacement,
          },
        ],
      ) => Some(bool_expr(t.insert(pattern, replacement))),
      (Self::Map(t), "KeyDrop", [key]) => Some(bool_expr(t.remove(key))),
      (Self::Map(t), "KeyExistsQ", [key]) => {
        Some(bool_expr(t.index(key).is_some()))
      }
      (Self::Map(t), "Lookup", [key]) => Some(t.index(key).map_or_else(
        || call("Missing", vec![str_expr("KeyAbsent"), key.clone()]),
        |i| t.entries[i].1.clone(),
      )),
      (Self::Array(a), "Elements", []) => Some(Expr::List(a.clone().into())),
      (Self::Array(a), "Append", [item]) => {
        a.push(item.clone());
        Some(object.clone())
      }
      (Self::Array(a), "DropAll", []) => {
        a.clear();
        Some(object.clone())
      }
      _ => None,
    }
  }
}

pub(crate) fn create(args: &[Expr]) -> Expr {
  static NEXT: AtomicU64 = AtomicU64::new(1);
  if let [Expr::String(kind), rest @ ..] = args
    && rest.len() <= 1
    && let Some(value) = Collection::new(kind, rest.first())
  {
    let id = i128::from(NEXT.fetch_add(1, Ordering::Relaxed));
    OBJECTS.with_borrow_mut(|objects| {
      objects.insert(id, Rc::new(RefCell::new(value)))
    });
    return call("DataStructure", vec![str_expr(kind), Expr::Integer(id)]);
  }
  unevaluated("CreateDataStructure", args)
}

fn handle(object: &Expr) -> Option<Handle> {
  if let Expr::FunctionCall { name, args } = object
    && name == "DataStructure"
    && let [Expr::String(kind), Expr::Integer(id)] = args.as_slice()
  {
    let h = OBJECTS.with_borrow(|objects| objects.get(id).cloned())?;
    if h.try_borrow().ok()?.kind() == kind {
      return Some(h);
    }
  }
  None
}

pub(crate) fn is_structure(object: &Expr, kind: Option<&Expr>) -> bool {
  handle(object).is_some_and(|h| {
    kind
      .is_none_or(|name| matches!(name,Expr::String(s) if h.borrow().kind()==s))
  })
}

pub(crate) fn normal(object: &Expr) -> Option<Expr> {
  Some(handle(object)?.borrow().normal())
}

pub(crate) fn apply(
  object: &Expr,
  args: &[Expr],
) -> Result<Expr, InterpreterError> {
  if let [Expr::String(method), rest @ ..] = args
    && let Some(h) = handle(object)
  {
    if method == "Part"
      && !rest.is_empty()
      && matches!(&*h.borrow(), Collection::Array(_))
    {
      let data = h.borrow().normal();
      return super::part_extraction::apply_part_indices(&data, rest);
    }
    if let Some(result) = h.borrow_mut().operation(object, method, rest) {
      return Ok(result);
    }
  }
  Ok(Expr::CurriedCall {
    func: Box::new(object.clone()),
    args: args.to_vec(),
  })
}

/// A handle prints as a snapshot. Guard recursive collections (for example
/// an array containing itself) while rendering their elements.
pub(crate) fn display(
  object: &Expr,
  form: crate::syntax::ExprForm,
) -> Option<String> {
  let handle = handle(object)?;
  let borrowed = handle.try_borrow_mut().ok()?;
  let data = match &*borrowed {
    Collection::Map(t) => list(
      t.entries
        .iter()
        .map(|(k, v)| rule_expr(k.clone(), v.clone())),
    ),
    other => other.normal(),
  };
  let properties = Expr::List(vec![rule_expr(str_expr("Data"), data)].into());
  let printed =
    call("DataStructure", vec![str_expr(borrowed.kind()), properties]);
  Some(crate::syntax::format_expr(&printed, form))
}
