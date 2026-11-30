use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Todo {
    pub id: u64,
    pub title: String,
    pub done: bool,
}

/// Fields to change on an existing todo. `None` leaves the field as it is.
#[derive(Debug, Default)]
pub struct TodoPatch {
    pub title: Option<String>,
    pub done: Option<bool>,
}

/// In-memory store, shared by every request through an `Arc`.
///
/// A `std::sync::Mutex` (not `tokio::sync::Mutex`) is enough: the lock is never held across an
/// `.await`, so it cannot block the async runtime for longer than a map operation.
#[derive(Debug, Default)]
pub struct TodoStore {
    inner: Mutex<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    next_id: u64,
    // BTreeMap keeps todos sorted by id, so listing returns them in creation order.
    todos: BTreeMap<u64, Todo>,
}

impl TodoStore {
    pub fn list(&self) -> Vec<Todo> {
        self.lock().todos.values().cloned().collect()
    }

    pub fn get(&self, id: u64) -> Option<Todo> {
        self.lock().todos.get(&id).cloned()
    }

    pub fn create(&self, title: String) -> Todo {
        let mut inner = self.lock();
        inner.next_id += 1;
        let todo = Todo {
            id: inner.next_id,
            title,
            done: false,
        };
        inner.todos.insert(todo.id, todo.clone());
        todo
    }

    pub fn update(&self, id: u64, patch: TodoPatch) -> Option<Todo> {
        let mut inner = self.lock();
        let todo = inner.todos.get_mut(&id)?;
        if let Some(title) = patch.title {
            todo.title = title;
        }
        if let Some(done) = patch.done {
            todo.done = done;
        }
        Some(todo.clone())
    }

    pub fn delete(&self, id: u64) -> Option<Todo> {
        self.lock().todos.remove(&id)
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // The mutex is poisoned only if a thread panicked while holding it. No critical section
        // above can leave `Inner` half-updated, so the data is still consistent: keep serving it.
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_assigns_increasing_ids() {
        let store = TodoStore::default();

        let first = store.create("first".to_owned());
        let second = store.create("second".to_owned());

        assert_eq!(first.id, 1);
        assert_eq!(second.id, 2);
        assert_eq!(store.list(), vec![first, second]);
    }

    #[test]
    fn update_changes_only_given_fields() {
        let store = TodoStore::default();
        let todo = store.create("write tests".to_owned());

        let patch = TodoPatch {
            title: None,
            done: Some(true),
        };
        let updated = store.update(todo.id, patch);

        assert_eq!(
            updated,
            Some(Todo {
                id: todo.id,
                title: "write tests".to_owned(),
                done: true,
            })
        );
    }

    #[test]
    fn missing_id_returns_none() {
        let store = TodoStore::default();

        assert_eq!(store.get(42), None);
        assert_eq!(store.update(42, TodoPatch::default()), None);
        assert_eq!(store.delete(42), None);
    }

    #[test]
    fn ids_are_not_reused_after_delete() {
        let store = TodoStore::default();
        let todo = store.create("temporary".to_owned());

        assert_eq!(store.delete(todo.id), Some(todo));
        assert_eq!(store.create("next".to_owned()).id, 2);
    }
}
