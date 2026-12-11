// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! What arrives before the app is ready for it (a notification click, a second launch) waits here, as the C# app's
//! `Early` queue holds clicks, and goes to the app in order once it says where.

use std::collections::VecDeque;
use std::sync::Mutex;

type Deliver<T> = Box<dyn Fn(T) + Send>;

pub(crate) struct Inbox<T> {
    state: Mutex<State<T>>,
}

struct State<T> {
    early: VecDeque<T>,
    deliver: Option<Deliver<T>>,
}

impl<T> Inbox<T> {
    pub(crate) fn new() -> Self {
        Self {
            state: Mutex::new(State {
                early: VecDeque::new(),
                deliver: None,
            }),
        }
    }

    /// Hands `item` to the app, or keeps it until the app is ready.
    pub(crate) fn push(&self, item: T) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match &state.deliver {
            // Delivered under the lock, so items reach the app in the order they came.
            Some(deliver) => deliver(item),
            None => state.early.push_back(item),
        }
    }

    /// From now on hands everything to `deliver`, starting with what waited, in order.
    pub(crate) fn deliver_to(&self, deliver: impl Fn(T) + Send + 'static) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        while let Some(item) = state.early.pop_front() {
            deliver(item);
        }
        state.deliver = Some(Box::new(deliver));
    }

    /// Stops handing items over (C#'s `Unregister`); later ones wait again.
    pub(crate) fn stop(&self) {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .deliver = None;
    }

    /// Takes what waited, without delivering it.
    pub(crate) fn take_waiting(&self) -> Vec<T> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .early
            .drain(..)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn early_items_wait_and_arrive_in_order() {
        let inbox = Inbox::new();
        inbox.push(1);
        inbox.push(2);
        let got = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&got);
        inbox.deliver_to(move |item| sink.lock().unwrap().push(item));
        inbox.push(3);
        assert_eq!(*got.lock().unwrap(), [1, 2, 3]);
        inbox.stop();
        inbox.push(4);
        assert_eq!(*got.lock().unwrap(), [1, 2, 3]);
        assert_eq!(inbox.take_waiting(), [4]);
        assert!(inbox.take_waiting().is_empty());
    }
}
