use std::cmp::Ordering;
use std::collections::BinaryHeap;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Tick(pub u64);

impl Tick {
    pub fn checked_add(self, ticks: u64) -> Option<Self> {
        self.0.checked_add(ticks).map(Self)
    }

    pub const fn elapsed_since(self, earlier: Self) -> u64 {
        self.0.saturating_sub(earlier.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TaskId(pub u64);

#[derive(Debug, thiserror::Error, Clone, Copy, PartialEq, Eq)]
pub enum SchedulerError {
    #[error("scheduled task capacity has been reached")]
    CapacityExceeded,
    #[error("scheduled task tick overflow")]
    TickOverflow,
    #[error("scheduled task identifier space is exhausted")]
    TaskIdExhausted,
    #[error("scheduled task sequence space is exhausted")]
    SequenceExhausted,
    #[error("maximum tasks to drain must be greater than zero")]
    InvalidDrainLimit,
}

struct ScheduledTask<T> {
    due: Tick,
    sequence: u64,
    id: TaskId,
    value: T,
}

impl<T> PartialEq for ScheduledTask<T> {
    fn eq(&self, other: &Self) -> bool {
        self.due == other.due && self.sequence == other.sequence
    }
}

impl<T> Eq for ScheduledTask<T> {}

impl<T> PartialOrd for ScheduledTask<T> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<T> Ord for ScheduledTask<T> {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .due
            .cmp(&self.due)
            .then_with(|| other.sequence.cmp(&self.sequence))
    }
}

pub struct TickScheduler<T> {
    max_tasks: usize,
    next_id: u64,
    next_sequence: u64,
    tasks: BinaryHeap<ScheduledTask<T>>,
}

impl<T> TickScheduler<T> {
    pub fn new(max_tasks: usize) -> Self {
        Self {
            max_tasks,
            next_id: 1,
            next_sequence: 0,
            tasks: BinaryHeap::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.tasks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tasks.is_empty()
    }

    pub fn max_tasks(&self) -> usize {
        self.max_tasks
    }

    pub fn schedule_at(&mut self, due: Tick, value: T) -> Result<TaskId, SchedulerError> {
        if self.tasks.len() >= self.max_tasks {
            return Err(SchedulerError::CapacityExceeded);
        }
        let id = TaskId(self.next_id);
        let next_id = self
            .next_id
            .checked_add(1)
            .ok_or(SchedulerError::TaskIdExhausted)?;
        let next_sequence = self
            .next_sequence
            .checked_add(1)
            .ok_or(SchedulerError::SequenceExhausted)?;

        self.tasks.push(ScheduledTask {
            due,
            sequence: self.next_sequence,
            id,
            value,
        });
        self.next_id = next_id;
        self.next_sequence = next_sequence;
        Ok(id)
    }

    pub fn schedule_after(
        &mut self,
        now: Tick,
        delay: u64,
        value: T,
    ) -> Result<TaskId, SchedulerError> {
        let due = now.checked_add(delay).ok_or(SchedulerError::TickOverflow)?;
        self.schedule_at(due, value)
    }

    pub fn pop_due(&mut self, now: Tick) -> Option<(TaskId, T)> {
        if self.tasks.peek().is_some_and(|task| task.due <= now) {
            let task = self.tasks.pop().expect("peeked task must remain present");
            return Some((task.id, task.value));
        }
        None
    }

    pub fn drain_due(
        &mut self,
        now: Tick,
        max_tasks: usize,
    ) -> Result<Vec<(TaskId, T)>, SchedulerError> {
        if max_tasks == 0 {
            return Err(SchedulerError::InvalidDrainLimit);
        }
        let mut due = Vec::with_capacity(max_tasks.min(self.tasks.len()));
        while due.len() < max_tasks {
            let Some(task) = self.pop_due(now) else {
                break;
            };
            due.push(task);
        }
        Ok(due)
    }
}

impl<T> Default for TickScheduler<T> {
    fn default() -> Self {
        Self::new(4096)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn executes_tasks_by_tick_then_insertion_order() {
        let mut scheduler = TickScheduler::new(8);
        scheduler.schedule_at(Tick(20), "later").unwrap();
        scheduler.schedule_at(Tick(10), "first").unwrap();
        scheduler.schedule_at(Tick(10), "second").unwrap();

        assert_eq!(scheduler.pop_due(Tick(9)), None);
        assert_eq!(
            scheduler.drain_due(Tick(10), 8).unwrap(),
            vec![
                (TaskId(2), "first"),
                (TaskId(3), "second"),
            ]
        );
        assert_eq!(
            scheduler.pop_due(Tick(20)),
            Some((TaskId(1), "later"))
        );
    }

    #[test]
    fn enforces_capacity_and_bounded_drain() {
        let mut scheduler = TickScheduler::new(3);
        for value in 0..3 {
            scheduler.schedule_at(Tick(1), value).unwrap();
        }
        assert_eq!(
            scheduler.schedule_at(Tick(1), 3),
            Err(SchedulerError::CapacityExceeded)
        );
        assert_eq!(scheduler.drain_due(Tick(1), 2).unwrap().len(), 2);
        assert_eq!(scheduler.len(), 1);
    }

    #[test]
    fn rejects_tick_overflow_and_zero_drain_limit() {
        let mut scheduler = TickScheduler::default();
        assert_eq!(
            scheduler.schedule_after(Tick(u64::MAX), 1, ()),
            Err(SchedulerError::TickOverflow)
        );
        assert_eq!(
            scheduler.drain_due(Tick(0), 0),
            Err(SchedulerError::InvalidDrainLimit)
        );
    }

    #[test]
    fn allocates_monotonic_task_ids() {
        let mut scheduler = TickScheduler::default();
        assert_eq!(scheduler.schedule_at(Tick(1), 1).unwrap(), TaskId(1));
        assert_eq!(scheduler.schedule_at(Tick(1), 2).unwrap(), TaskId(2));
    }
}
