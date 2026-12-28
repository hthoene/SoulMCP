//! Calls that end later: those that wait for a person, and those that take long.

use std::collections::BTreeMap;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use soulkit_api::sdk::calls::Data;

use crate::gate::now;
use crate::journal::Shown;
use crate::share::who_gives_way;
use crate::told::{Question, Told};
use crate::trust::Person;
use crate::usage::Full;

/// Jobs that are kept at most.
const MOST: usize = 64;
/// How long a result waits for its agent.
pub const KEPT: Duration = Duration::from_secs(3600);

/// A call that a person is asked about, or that takes long.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    /// The id of the key.
    pub id: String,
    /// Its name.
    pub key: String,
    /// The full name of the function.
    pub function: String,
    /// The player it is done for.
    pub player: Option<Person>,
    /// What the function is given: nothing is read a second time.
    pub input: Data,
    /// The same for people.
    pub shown: Shown,
    /// What it does, or would do after a yes.
    pub question: Question,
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

/// The same without what belongs to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// It waits for a person.
    Waits,
    /// It runs.
    Runs,
    /// It has ended.
    Ended,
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
    /// When it was asked for, in seconds since 1970.
    pub at: u64,
    /// The share of it that is done, if its function knows that.
    pub share: Option<f64>,
    /// What it is doing at the moment, if its function says that.
    pub doing: Option<String>,
    /// Whether it shall stop at its next step.
    pub is_cancelled: bool,
}

impl Job {
    const fn new(number: u64, asked: Asked, state: State, at: u64) -> Self {
        Self {
            number,
            asked,
            state,
            at,
            share: None,
            doing: None,
            is_cancelled: false,
        }
    }

    const fn has_ended(&self) -> bool {
        matches!(self.state, State::Ended(..))
    }
}

#[derive(Debug, Default)]
struct Inner {
    all: BTreeMap<u64, Job>,
    last: u64,
}

impl Inner {
    /// The call of the same key with the same input that has not ended.
    fn same(&self, asked: &Asked) -> Option<&Job> {
        self.all.values().find(|job| {
            let own = &job.asked;
            let is_same = own.function == asked.function
                && own.input == asked.input
                && own.player == asked.player;
            own.id == asked.id && is_same && !job.has_ended()
        })
    }

    /// How many jobs of a key are in such a state.
    fn count(&self, id: &str, is_it: impl Fn(&State) -> bool) -> u32 {
        let own = self.all.values().filter(|job| job.asked.id == id);
        let count = own.filter(|job| is_it(&job.state)).count();
        u32::try_from(count).unwrap_or(u32::MAX)
    }

    /// Whether a key has less than `most` questions open; 0 for any number.
    fn has_room(&self, id: &str, most: u32) -> Result<(), Full> {
        if most > 0 && self.count(id, |state| matches!(state, State::Waits(_))) >= most {
            return Err(Full::Questions(most));
        }
        Ok(())
    }

    /// Adds a job. If there are too many, the oldest result goes of the key that has the most.
    fn add(&mut self, asked: Asked, state: State) -> Result<Job, Full> {
        if self.all.len() >= MOST {
            let ended = self.all.values().filter_map(|job| match &job.state {
                State::Ended(at, _) => Some((job.asked.id.as_str(), (*at, job.number))),
                _ => None,
            });
            let (_, oldest) = who_gives_way(ended, &asked.id).ok_or(Full::AllJobs(MOST))?;
            self.all.remove(&oldest);
        }
        self.last += 1;
        let job = Job::new(self.last, asked, state, now());
        self.all.insert(job.number, job.clone());
        Ok(job)
    }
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
    /// its call while a person thinks does not ask again. Not if the key has `most` questions open,
    /// 0 for any number, or if `may` has something against a new one.
    pub fn ask(
        &self,
        asked: Asked,
        until: Instant,
        most: u32,
        may: impl FnOnce() -> Result<(), Full>,
    ) -> Result<(Job, bool), Full> {
        let mut inner = self.inner();
        if let Some(same) = inner.same(&asked) {
            return Ok((same.clone(), false));
        }
        inner.has_room(&asked.id, most)?;
        may()?;
        Ok((inner.add(asked, State::Waits(until))?, true))
    }

    /// Notes a call that takes long and begins now, like [`ask`](Self::ask). Not if `most` of the key
    /// run already; 0 for any number.
    pub fn start(&self, asked: Asked, most: u32) -> Result<(Job, bool), Full> {
        let mut inner = self.inner();
        if let Some(same) = inner.same(&asked) {
            return Ok((same.clone(), false));
        }
        if most > 0 && inner.count(&asked.id, |state| matches!(state, State::Runs)) >= most {
            return Err(Full::Jobs(most));
        }
        Ok((inner.add(asked, State::Runs)?, true))
    }

    /// Lets a job that runs wait for a person, since its function wants that. The error as in
    /// [`ask`](Self::ask); `None` if there is no such job.
    pub fn ask_first(
        &self,
        number: u64,
        question: Question,
        until: Instant,
        most: u32,
        may: impl FnOnce() -> Result<(), Full>,
    ) -> Option<Result<Job, Full>> {
        let mut inner = self.inner();
        let id = inner.all.get(&number)?.asked.id.clone();
        if let Err(full) = inner.has_room(&id, most).and_then(|()| may()) {
            return Some(Err(full));
        }
        let job = inner.all.get_mut(&number)?;
        job.state = State::Waits(until);
        job.asked.question = question;
        let job = job.clone();
        drop(inner);
        self.bell.notify_all();
        Some(Ok(job))
    }

    /// Asks once more about a job that a person has agreed to and that would do something else now.
    /// It is a new job with a number of its own, so that nobody who still answers the old question
    /// agrees to this one. `None` if there is no room.
    pub fn ask_again(&self, number: u64, question: Question, until: Instant) -> Option<Job> {
        let mut inner = self.inner();
        let asked = Asked {
            question,
            ..inner.all.get(&number)?.asked.clone()
        };
        inner.add(asked, State::Waits(until)).ok()
    }

    /// Notes how far a job is.
    pub fn is_at(&self, number: u64, share: Option<f64>, doing: &str) {
        if let Some(job) = self.inner().all.get_mut(&number) {
            job.share = share
                .filter(|share| share.is_finite())
                .map(|share| share.clamp(0.0, 1.0));
            job.doing = (!doing.is_empty()).then(|| doing.to_owned());
        }
    }

    /// Whether a job shall stop: it was cancelled, or its key does not count any more.
    pub fn is_cancelled(&self, number: u64) -> bool {
        self.inner()
            .all
            .get(&number)
            .is_none_or(|job| job.is_cancelled)
    }

    /// Takes back a question, or tells a job that runs to stop at its next step. Answers the job, and
    /// whether it was a question. `None` if the key has no such job.
    pub fn cancel(&self, number: u64, id: &str, now: Instant) -> Option<(Job, bool)> {
        let mut inner = self.inner();
        let job = inner
            .all
            .get_mut(&number)
            .filter(|job| job.asked.id == id)?;
        let was_question = matches!(job.state, State::Waits(_));
        if was_question {
            let told = Told::error("You have taken it back, so nothing has happened.");
            job.state = State::Ended(now, told);
        } else if !job.has_ended() {
            job.is_cancelled = true;
        }
        let job = job.clone();
        drop(inner);
        self.bell.notify_all();
        Some((job, was_question))
    }

    /// The jobs of a key, the newest first, without what there is to see.
    pub fn of(&self, id: &str) -> Vec<Job> {
        let inner = self.inner();
        let own = inner.all.values().rev().filter(|job| job.asked.id == id);
        let plain = |job: &Job| {
            let state = match &job.state {
                State::Ended(at, told) => State::Ended(
                    *at,
                    Told {
                        data: None,
                        picture: None,
                        ..told.clone()
                    },
                ),
                state => state.clone(),
            };
            let doing = job.doing.clone();
            let asked = job.asked.clone();
            Job {
                asked,
                state,
                doing,
                ..*job
            }
        };
        own.map(plain).collect()
    }

    /// Forgets a job whose answer the agent has got already.
    pub fn forget(&self, number: u64) {
        self.inner().all.remove(&number);
    }

    /// Goes on from the time before a restart: numbers after `last`, and the calls that were cut off,
    /// each with what its agent is told.
    pub fn go_on_from(&self, last: u64, cut_off: Vec<(u64, u64, Asked, Told)>, now: Instant) {
        let mut inner = self.inner();
        inner.last = inner.last.max(last);
        for (number, at, asked, told) in cut_off.into_iter().take(MOST) {
            let job = Job::new(number, asked, State::Ended(now, told), at);
            inner.all.entry(number).or_insert(job);
        }
    }

    /// How far a job is.
    pub fn phase(&self, number: u64) -> Option<Phase> {
        self.inner().all.get(&number).map(|job| match job.state {
            State::Waits(_) => Phase::Waits,
            State::Runs => Phase::Runs,
            State::Ended(..) => Phase::Ended,
        })
    }

    /// The number of the question about the same call that waits for a person.
    pub fn question(&self, asked: &Asked) -> Option<u64> {
        let inner = self.inner();
        let same = inner.same(asked);
        same.filter(|job| matches!(job.state, State::Waits(_)))
            .map(|job| job.number)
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

    /// Notes how a job that runs has ended.
    pub fn end(&self, number: u64, told: Told, now: Instant) {
        if let Some(job) = self.inner().all.get_mut(&number)
            && matches!(job.state, State::Runs)
        {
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

    /// Forgets everything of the keys that do not count any more. Their work stops at its next step.
    pub fn retain(&self, counts: impl Fn(&str) -> bool) {
        self.inner().all.retain(|_, job| counts(&job.asked.id));
        self.bell.notify_all();
    }

    /// Whether there is anything to look after.
    pub fn is_empty(&self) -> bool {
        self.inner().all.is_empty()
    }

    /// Waits until a job of this key has ended, or also only until it waits for a person if not
    /// `to_the_end`. Not longer than `time`, and only while `is_wanted`, which is asked once a second.
    /// Answers how far it is then.
    pub fn wait(
        &self,
        number: u64,
        id: &str,
        time: Duration,
        to_the_end: bool,
        is_wanted: &dyn Fn() -> bool,
    ) -> Option<Job> {
        let end = Instant::now() + time;
        let mut inner = self.inner();
        loop {
            let job = inner.all.get(&number).filter(|job| job.asked.id == id)?;
            let left = end.saturating_duration_since(Instant::now());
            let has_ended = match job.state {
                State::Ended(..) => true,
                State::Waits(_) => !to_the_end,
                State::Runs => false,
            };
            if has_ended || left.is_zero() || !is_wanted() {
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
            player: None,
            id: id.to_owned(),
            key: "helper".to_owned(),
            function: "a.b".to_owned(),
            input: Data::Int(input),
            shown: Shown::of(&input.into()),
            question: Question::default(),
        }
    }

    #[test]
    fn a_question_is_asked_once_and_answered_once() {
        let (jobs, now) = (Jobs::default(), Instant::now());
        let until = now + KEPT;
        let (job, is_new) = jobs.ask(asked("k", 1), until, 2, || Ok(())).unwrap();
        assert!(is_new);
        assert_eq!(
            jobs.ask(asked("k", 1), until, 2, || Ok(())),
            Ok((job, false))
        );
        assert!(jobs.ask(asked("k", 2), until, 2, || Ok(())).is_ok());
        assert_eq!(
            jobs.ask(asked("k", 3), until, 2, || Ok(())),
            Err(Full::Questions(2))
        );
        assert!(
            jobs.ask(asked("l", 1), until, 2, || Ok(()))
                .is_ok_and(|(_, is_new)| is_new)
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
    fn work_that_runs_is_counted_and_stops_when_told() {
        let (jobs, now) = (Jobs::default(), Instant::now());
        jobs.go_on_from(7, Vec::new(), now);
        assert!(
            jobs.start(asked("k", 1), 1)
                .is_ok_and(|(job, is_new)| job.number == 8 && is_new)
        );
        assert!(
            jobs.start(asked("k", 1), 1)
                .is_ok_and(|(job, is_new)| job.number == 8 && !is_new)
        );
        assert_eq!(jobs.start(asked("k", 2), 1), Err(Full::Jobs(1)));
        // Questions have a limit of their own.
        assert!(jobs.ask(asked("k", 3), now + KEPT, 1, || Ok(())).is_ok());
        jobs.is_at(8, Some(1.5), "saving");
        let job = jobs.get(8).unwrap();
        assert_eq!(
            (job.share, job.doing.as_deref()),
            (Some(1.0), Some("saving"))
        );
        assert_eq!(jobs.cancel(8, "other", now), None);
        assert!(!jobs.is_cancelled(8));
        assert!(
            jobs.cancel(8, "k", now)
                .is_some_and(|(_, was_question)| !was_question)
        );
        assert!(jobs.is_cancelled(8) && jobs.is_cancelled(99));
        assert!(
            jobs.cancel(9, "k", now)
                .is_some_and(|(_, was_question)| was_question)
        );
        assert_eq!(jobs.take(9, now), None);
        jobs.end(8, Told::error("x"), now);
        assert!(jobs.of("k").iter().all(Job::has_ended) && jobs.of("k").len() == 2);
    }

    #[test]
    fn a_key_pushes_out_only_its_own_results() {
        let (jobs, now) = (Jobs::default(), Instant::now());
        let asks = |id: &str, input| {
            let (job, _) = jobs
                .ask(asked(id, input), now + KEPT, 0, || Ok(()))
                .unwrap();
            jobs.cancel(job.number, id, now);
        };
        asks("quiet", 0);
        (0..200).for_each(|input| asks("busy", input));
        assert_eq!(
            (jobs.of("quiet").len(), jobs.of("busy").len()),
            (1, MOST - 1)
        );
    }

    #[test]
    fn whoever_waits_hears_the_end_at_once() {
        let (jobs, now) = (Jobs::default(), Instant::now());
        jobs.ask(asked("k", 1), now + KEPT, 1, || Ok(())).unwrap();
        let hour = Duration::from_secs(3600);
        assert_eq!(jobs.wait(1, "other", hour, true, &|| true), None);
        let short = jobs.wait(1, "k", Duration::from_millis(1), true, &|| true);
        assert!(matches!(short.unwrap().state, State::Waits(_)));
        assert!(jobs.wait(1, "k", hour, true, &|| false).is_some());
        std::thread::scope(|scope| {
            let waits = scope.spawn(|| jobs.wait(1, "k", hour, true, &|| true));
            assert!(jobs.take(1, now).is_some());
            jobs.end(1, Told::error("x"), now);
            let state = waits.join().unwrap().unwrap().state;
            assert!(matches!(state, State::Ended(_, told) if told.text == "x"));
        });
    }
}
