//! Questions to people, and what becomes of a call after a yes.

use std::collections::BTreeMap;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::Value;
use soulkit_api::sdk::calls::Data;

use crate::told::Told;

/// Jobs that are kept at most.
const MOST: usize = 64;
/// How long a result waits for its agent.
const KEPT: Duration = Duration::from_secs(3600);

/// A call that a person is asked about.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    /// The id of the key.
    pub id: String,
    /// Its name.
    pub key: String,
    /// The full name of the function.
    pub function: String,
    /// What the function is given after a yes: nothing is read a second time.
    pub input: Data,
    /// The same for people.
    pub shown: Value,
    /// What would happen, in words.
    pub text: String,
}

/// How far a job is.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// It waits for a person until then.
    Waits(Instant),
    /// It runs.
    Runs,
    /// It has ended, at that time, and this is what the agent is told.
    Ended(Instant, Told),
}

/// A call that ends later.
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    /// Its number, for people and the agent.
    pub number: u64,
    /// The call.
    pub asked: Asked,
    /// How far it is.
    pub state: State,
}

#[derive(Debug, Default)]
struct Inner {
    all: BTreeMap<u64, Job>,
    last: u64,
}

/// All jobs.
#[derive(Debug, Default)]
pub struct Jobs {
    inner: Mutex<Inner>,
    /// Rings with each change.
    bell: Condvar,
}

impl Jobs {
    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Asks a question and answers the job, and whether it is a new one: an agent that repeats
    /// its call while a person thinks does not ask again. `None` if the key has `most` questions
    /// open.
    pub fn ask(&self, asked: Asked, until: Instant, most: usize) -> Option<(Job, bool)> {
        let mut inner = self.inner();
        let own = inner.all.values().filter(|job| job.asked.id == asked.id);
        let open: Vec<_> = own
            .filter(|job| !matches!(job.state, State::Ended(..)))
            .collect();
        let is_same =
            |job: &&&Job| job.asked.function == asked.function && job.asked.input == asked.input;
        if let Some(same) = open.iter().find(is_same) {
            return Some((Job::clone(same), false));
        }
        if open.len() >= most {
            return None;
        }
        if inner.all.len() >= MOST {
            let ended = |job: &Job| match &job.state {
                State::Ended(at, _) => Some((*at, job.number)),
                _ => None,
            };
            let (_, oldest) = inner.all.values().filter_map(ended).min()?;
            inner.all.remove(&oldest);
        }
        inner.last += 1;
        let job = Job {
            number: inner.last,
            asked,
            state: State::Waits(until),
        };
        inner.all.insert(job.number, job.clone());
        Some((job, true))
    }

    /// A job.
    pub fn get(&self, number: u64) -> Option<Job> {
        self.inner().all.get(&number).cloned()
    }

    /// The questions that wait for a person.
    pub fn questions(&self) -> Vec<Job> {
        let inner = self.inner();
        let waits = |job: &&Job| matches!(job.state, State::Waits(_));
        inner.all.values().filter(waits).cloned().collect()
    }

    /// Takes a question that waits, so that it can run or be refused. Only one person gets it.
    pub fn take(&self, number: u64, now: Instant) -> Option<Job> {
        let mut inner = self.inner();
        let job = inner.all.get_mut(&number)?;
        if !matches!(job.state, State::Waits(until) if now < until) {
            return None;
        }
        job.state = State::Runs;
        Some(job.clone())
    }

    /// Notes how a job has ended.
    pub fn end(&self, number: u64, told: Told, now: Instant) {
        if let Some(job) = self.inner().all.get_mut(&number) {
            job.state = State::Ended(now, told);
        }
        self.bell.notify_all();
    }

    /// Ends the questions nobody has answered, and forgets old results. Answers the first ones.
    pub fn tidy(&self, now: Instant) -> Vec<Job> {
        let mut inner = self.inner();
        inner.all.retain(|_, job| match job.state {
            State::Ended(at, _) => now.saturating_duration_since(at) < KEPT,
            _ => true,
        });
        let late = |job: &&mut Job| matches!(job.state, State::Waits(until) if until <= now);
        let late = inner.all.values_mut().filter(late);
        let late: Vec<_> = late
            .map(|job| {
                let told = Told::error("Nobody has answered, so nothing has happened.");
                job.state = State::Ended(now, told);
                job.clone()
            })
            .collect();
        drop(inner);
        if !late.is_empty() {
            self.bell.notify_all();
        }
        late
    }

    /// Forgets everything of the keys that do not count any more.
    pub fn retain(&self, counts: impl Fn(&str) -> bool) {
        self.inner().all.retain(|_, job| counts(&job.asked.id));
        self.bell.notify_all();
    }

    /// Whether there is anything to look after.
    pub fn is_empty(&self) -> bool {
        self.inner().all.is_empty()
    }

    /// Waits until a job of this key has ended, but not longer than `time` and only while
    /// `is_wanted`, which is asked once a second. Answers how far it is then.
    pub fn wait(
        &self,
        number: u64,
        id: &str,
        time: Duration,
        is_wanted: &dyn Fn() -> bool,
    ) -> Option<Job> {
        let end = Instant::now() + time;
        let mut inner = self.inner();
        loop {
            let job = inner.all.get(&number).filter(|job| job.asked.id == id)?;
            let left = end.saturating_duration_since(Instant::now());
            if matches!(job.state, State::Ended(..)) || left.is_zero() || !is_wanted() {
                return Some(job.clone());
            }
            let left = left.min(Duration::from_secs(1));
            let woken = self.bell.wait_timeout(inner, left);
            inner = woken.unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// Wakes all who wait, so that they look whether they are still wanted.
    pub fn ring(&self) {
        self.bell.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(id: &str, input: i64) -> Asked {
        Asked {
            id: id.to_owned(),
            key: "helper".to_owned(),
            function: "a.b".to_owned(),
            input: Data::Int(input),
            shown: input.into(),
            text: String::new(),
        }
    }

    #[test]
    fn a_question_is_asked_once_and_answered_once() {
        let (jobs, now) = (Jobs::default(), Instant::now());
        let until = now + KEPT;
        let (job, is_new) = jobs.ask(asked("k", 1), until, 2).unwrap();
        assert!(is_new);
        assert_eq!(jobs.ask(asked("k", 1), until, 2), Some((job, false)));
        assert!(jobs.ask(asked("k", 2), until, 2).is_some());
        assert_eq!(jobs.ask(asked("k", 3), until, 2), None);
        assert!(
            jobs.ask(asked("l", 1), until, 2)
                .is_some_and(|(_, is_new)| is_new)
        );
        assert_eq!(jobs.take(1, now).unwrap().asked, asked("k", 1));
        assert_eq!(jobs.take(1, now), None);
        assert_eq!(jobs.questions().len(), 2);
        assert_eq!(jobs.take(2, until), None);
        assert_eq!(jobs.tidy(until).len(), 2);
        let told = |number| match jobs.get(number)?.state {
            State::Ended(_, told) => Some(told.text),
            _ => None,
        };
        assert!(told(2).is_some_and(|text| text.starts_with("Nobody has answered")));
    }

    #[test]
    fn whoever_waits_hears_the_end_at_once() {
        let (jobs, now) = (Jobs::default(), Instant::now());
        jobs.ask(asked("k", 1), now + KEPT, 1).unwrap();
        let hour = Duration::from_secs(3600);
        assert_eq!(jobs.wait(1, "other", hour, &|| true), None);
        let short = jobs.wait(1, "k", Duration::from_millis(1), &|| true);
        assert!(matches!(short.unwrap().state, State::Waits(_)));
        assert!(jobs.wait(1, "k", hour, &|| false).is_some());
        std::thread::scope(|scope| {
            let waits = scope.spawn(|| jobs.wait(1, "k", hour, &|| true));
            jobs.end(1, Told::error("x"), now);
            let state = waits.join().unwrap().unwrap().state;
            assert!(matches!(state, State::Ended(_, told) if told.text == "x"));
        });
    }
}
