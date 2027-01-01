//! An engine that the test holds: the work changes without the window, an answer fails, or the connection ends.

use crate::common::ANSWER;
use demo::{Demo, NOW};
use protocol::{
    Change, Command, Live, Refusal, RefusalCode,
    wire::{FromEngine, ToEngine},
};
use stage::Stage;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};
use ui::prelude::Look;
use window::{
    Page, Shell,
    client::{Client, Incoming, Link, greeting},
    screens,
};

/// What the engine does with a frame.
#[derive(Clone, Copy)]
pub enum Does {
    Answers,
    Refuses,
    /// The answer does not come.
    Waits,
}

type Rule = fn(&ToEngine) -> Does;

pub struct Engine {
    demo: Rc<RefCell<Demo>>,
    sender: async_channel::Sender<Incoming>,
    pub on: Rc<Cell<Rule>>,
    /// The commands that the window sent, in order.
    pub heard: Rc<RefCell<Vec<Command>>>,
    /// How many times the window asked the link for the engine.
    pub claims: Rc<Cell<usize>>,
}

impl Engine {
    /// The window on a page of this demo.
    pub fn open(demo: Demo, page: Page) -> (Self, Stage) {
        let (sender, input) = async_channel::unbounded();
        let always: Rule = |_| Does::Answers;
        let (demo, on) = (Rc::new(RefCell::new(demo)), Rc::new(Cell::new(always)));
        let engine = Self { demo, sender, on, heard: Rc::default(), claims: Rc::default() };
        engine.come(Incoming::Connected);
        for answer in greeting().into_iter().flat_map(|frame| engine.demo.borrow_mut().handle(frame)) {
            engine.come(Incoming::Frame(Box::new(answer)));
        }
        let out = {
            let (demo, sender, on) = (engine.demo.clone(), engine.sender.clone(), engine.on.clone());
            let heard = engine.heard.clone();
            move |frame: ToEngine| {
                if let ToEngine::Command { command, .. } = &frame {
                    heard.borrow_mut().push(command.clone());
                }
                let refusal = Refusal::new(RefusalCode::Failed, "The disk is full.");
                let answers = match (on.get()(&frame), frame) {
                    (Does::Refuses, ToEngine::Command { id, .. }) => vec![FromEngine::Ack { id, result: Err(refusal) }],
                    (Does::Refuses, ToEngine::Query { id, .. }) => vec![FromEngine::Reply { id, result: Err(refusal) }],
                    (Does::Waits, _) => Vec::new(),
                    (_, frame) => demo.borrow_mut().handle(frame),
                };
                for answer in answers {
                    sender.try_send(Incoming::Frame(Box::new(answer))).expect("the window listens");
                }
            }
        };
        let mut stage = Stage::new(Look::default()).expect("a stage");
        stage.update(|cx| {
            screens::install(Demo::empty(), cx);
            let claims = engine.claims.clone();
            let link = Link { out: Box::new(out), input, claim: Box::new(move || claims.set(claims.get() + 1)) };
            Client::install(link, Some(NOW), jiff::tz::TimeZone::UTC, cx);
        });
        stage.open(stage::SIZE, |window, cx| Shell::new(None, Some(page), window, cx)).expect("the window opens");
        stage.wait(ANSWER);
        (engine, stage)
    }

    pub fn come(&self, incoming: Incoming) {
        self.sender.try_send(incoming).expect("the window listens");
    }

    /// Someone else changes an object.
    pub fn put(&self, stage: &mut Stage, change: Change) {
        self.put_all(stage, vec![change]);
    }

    /// The same for many objects at one time.
    pub fn put_all(&self, stage: &mut Stage, changes: Vec<Change>) {
        changes.iter().for_each(|change| self.demo.borrow_mut().put(change.clone()));
        self.come(Incoming::Frame(Box::new(FromEngine::Changes { seq: u64::MAX, changes })));
        stage.wait(ANSWER);
    }

    /// The time of the effects goes by: the forge, the tracker and the timers answer.
    pub fn pass(&self, stage: &mut Stage, time: Duration) {
        let frames = self.demo.borrow_mut().tick(time);
        frames.into_iter().for_each(|frame| self.come(Incoming::Frame(Box::new(frame))));
        stage.wait(ANSWER);
    }

    pub fn live(&self, stage: &mut Stage, live: Live) {
        self.come(Incoming::Frame(Box::new(FromEngine::Live(live))));
        stage.wait(ANSWER);
    }

    pub fn lose(&self, stage: &mut Stage) {
        self.come(Incoming::Lost);
        stage.wait(ANSWER);
    }
}
