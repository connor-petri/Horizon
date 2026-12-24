use std::collections::VecDeque;

pub struct DeletionQueue {
    deletors:   VecDeque<Box<dyn FnOnce()>>,
}

impl DeletionQueue {
    pub fn new() -> Self {
        Self { deletors: VecDeque::new() }
    }

    pub fn push_fn(&mut self, function: Box<dyn FnOnce()>) {
        self.deletors.push_back(function);
    }

    pub fn flush(&mut self) {
        while let Some(function) = self.deletors.pop_back() {
            function();
        }

        self.deletors.clear();
    }
}