use super::*;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

mod poison;
mod poll_peers;
mod rounds;

fn packet(cfg: Config, member: u8, term: u64, call: Call) -> Packet {
    Packet {
        config: cfg,
        member,
        term,
        call,
    }
}

fn promises(cfg: Config, term: u64, members: &[u8]) -> Vec<Packet> {
    members
        .iter()
        .map(|&m| packet(cfg, m, term, Call::Promise))
        .collect()
}

struct Real {
    net: TestNet,
    cfg: Config,
    term: [u64; 3],
}

impl Real {
    fn new(net: &TestNet, cfg: Config) -> Self {
        Self {
            net: net.clone(),
            cfg,
            term: [0; 3],
        }
    }

    fn get(&mut self, member: u8) -> Response {
        let term = &mut self.term[member as usize];
        *term += 1;
        let response = self
            .net
            .send(member, &packet(self.cfg, member, *term, Call::Promise))
            .unwrap();
        assert_eq!(response.member, member);
        response
    }
}

struct Probe {
    net: TestNet,
    sends: AtomicUsize,
}

impl Probe {
    fn new(net: &TestNet) -> Self {
        Self {
            net: net.clone(),
            sends: AtomicUsize::new(0),
        }
    }

    fn sends(&self) -> usize {
        self.sends.load(Ordering::SeqCst)
    }
}

impl Network for Probe {
    fn send(&self, id: u8, p: &Packet) -> Option<Response> {
        self.sends.fetch_add(1, Ordering::SeqCst);
        self.net.send(id, p)
    }
}

#[derive(Default)]
struct Control {
    submits: usize,
    submitted: Vec<(Ticket, Packet)>,
    cancelled: Vec<Ticket>,
    replies: VecDeque<Result<Option<Completion>>>,
    fail_submit: Option<usize>,
}

impl Control {
    fn reply(&mut self, ticket: Ticket, response: Option<Response>) {
        self.replies
            .push_back(Ok(Some(Completion { ticket, response })));
    }

    fn poll_err(&mut self, failure: Failure) {
        self.replies.push_back(Err(failure));
    }
}

struct ScriptPort {
    shared: Arc<Mutex<Control>>,
}

fn scripted() -> (ScriptPort, Arc<Mutex<Control>>) {
    let control = Arc::new(Mutex::new(Control::default()));
    (
        ScriptPort {
            shared: control.clone(),
        },
        control,
    )
}

impl CompletionPort for ScriptPort {
    fn submit(&mut self, ticket: Ticket, packet: Packet) -> Result<()> {
        let mut c = self.shared.lock().map_err(|_| Failure::Unavailable)?;
        let index = c.submits;
        c.submits += 1;
        if c.fail_submit == Some(index) {
            return Err(Failure::Unavailable);
        }
        c.submitted.push((ticket, packet));
        Ok(())
    }

    fn poll(&mut self) -> Result<Option<Completion>> {
        let mut c = self.shared.lock().map_err(|_| Failure::Unavailable)?;
        match c.replies.pop_front() {
            Some(reply) => reply,
            None => Ok(None),
        }
    }

    fn cancel(&mut self, ticket: Ticket) {
        if let Ok(mut c) = self.shared.lock() {
            c.cancelled.push(ticket);
        }
    }
}

fn tickets(control: &Arc<Mutex<Control>>) -> Vec<Ticket> {
    let c = control.lock().unwrap();
    c.submitted.iter().map(|(ticket, _)| *ticket).collect()
}

fn finish<P: CompletionPort>(job: &mut Submitted<'_, P>) -> Result<Vec<Option<Response>>> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(results) = job.try_complete()? {
            return Ok(results);
        }
        assert!(Instant::now() < deadline, "completion deadline");
        std::thread::yield_now();
    }
}
