use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use hickory_proto::op::OpCode;
use hickory_proto::rr::Record;
use hickory_proto::rr::rdata::{A, TXT};
use tokio::task::JoinSet;

use super::*;

/// A name server that answers the question numbered `n`, from 0, with `reply(n, question)`, or leaves it unanswered.
struct Scripted {
    address: SocketAddr,
    asked: Arc<AtomicUsize>,
    _answering: JoinSet<()>,
}

impl Scripted {
    async fn new(reply: impl Fn(usize, Message) -> Option<Vec<u8>> + Send + 'static) -> Self {
        let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let address = socket.local_addr().unwrap();
        let asked = Arc::new(AtomicUsize::new(0));
        let mut answering = JoinSet::new();
        let count = Arc::clone(&asked);
        answering.spawn(async move {
            let mut question = [0_u8; 512];
            loop {
                let (length, from) = socket.recv_from(&mut question).await.unwrap();
                let n = count.fetch_add(1, Ordering::SeqCst);
                if let Some(reply) = reply(n, Message::from_vec(&question[..length]).unwrap()) {
                    socket.send_to(&reply, from).await.unwrap();
                }
            }
        });
        Self { address, asked, _answering: answering }
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
}

/// The answer to `question` with `code`, and for one about an A or a TXT record that exists, what it holds.
fn reply(question: &Message, code: ResponseCode) -> Vec<u8> {
    let mut reply = Message::response(question.metadata.id, OpCode::Query);
    reply.metadata.response_code = code;
    let asked = question.queries[0].clone();
    let held = match asked.query_type() {
        RecordType::A => Some(RData::A(A::new(127, 0, 0, 7))),
        RecordType::TXT => Some(RData::TXT(TXT::try_new(["a value".as_bytes()].into_iter()).unwrap())),
        _ => None,
    };
    if let (ResponseCode::NoError, Some(held)) = (code, held) {
        reply.add_answer(Record::from_rdata(asked.name().clone(), 60, held));
    }
    reply.to_vec().unwrap()
}

#[tokio::test]
async fn a_question_whose_datagram_was_lost_is_asked_again() {
    let loses_the_first = |n, question: Message| (n > 0).then(|| reply(&question, ResponseCode::NoError));
    let (names, values) = (Scripted::new(loses_the_first).await, Scripted::new(loses_the_first).await);
    let (addresses, txt) =
        tokio::join!(ask(names.address, "shop.weft.app"), ask_txt(values.address, "shop.weft.app"));
    assert_eq!(addresses.unwrap(), Answered::Addresses(vec!["127.0.0.7".parse().unwrap()]));
    assert_eq!(txt.unwrap(), ["a value"]);
}

/// On a clock that jumps to the next thing waited for, so nothing here takes the 60 seconds.
#[tokio::test(start_paused = true)]
async fn a_server_that_never_answers_is_given_up_after_a_minute_and_named() {
    let silent = Scripted::new(|_, _| None).await;
    // Its A question is answered the tenth time and its AAAA never: the minute is for both.
    let half = Scripted::new(|n, question| {
        let is_a = question.queries[0].query_type() == RecordType::A;
        (is_a && n >= 9).then(|| reply(&question, ResponseCode::NoError))
    })
    .await;
    let minute = Duration::from_secs(60)..Duration::from_secs(61);
    for server in [&silent, &half] {
        let began = Instant::now();
        let error = ask(server.address, "shop.weft.app").await.unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(error.to_string().contains(&server.address.to_string()), "{error}");
        assert!(minute.contains(&began.elapsed()), "{:?}", began.elapsed());
    }
    let (began, before) = (Instant::now(), silent.asked());
    let error = ask_txt(silent.address, "shop.weft.app").await.unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    assert!(minute.contains(&began.elapsed()), "{:?}", began.elapsed());
    assert_eq!((before, silent.asked()), (30, 60), "each question waits 2 seconds");
}

/// On a clock that stands still, so a machine that stops this test for 2 seconds has no question asked again.
#[tokio::test(start_paused = true)]
async fn whatever_a_server_does_answer_counts_at_once() {
    // While a blocking task runs, tokio does not move a paused clock on by itself.
    let (_held, hold) = std::sync::mpsc::channel::<()>();
    tokio::task::spawn_blocking(move || hold.recv());
    for (code, expected) in [
        (ResponseCode::NXDomain, Answered::NoSuchName),
        (ResponseCode::Refused, Answered::Refused),
        (ResponseCode::ServFail, Answered::Other(ResponseCode::ServFail.to_string())),
    ] {
        let server = Scripted::new(move |_, question| Some(reply(&question, code))).await;
        assert_eq!(ask(server.address, "shop.weft.app").await.unwrap(), expected);
        assert_eq!(ask_txt(server.address, "shop.weft.app").await.unwrap(), Vec::<String>::new(), "{code}");
        assert_eq!(server.asked(), 2, "{code}: one question each");
    }
    let empty = Scripted::new(|_, question| {
        Some(Message::response(question.metadata.id, OpCode::Query).to_vec().unwrap())
    })
    .await;
    assert_eq!(ask_txt(empty.address, "shop.weft.app").await.unwrap(), Vec::<String>::new());
    assert_eq!(empty.asked(), 1);
    let garbled = Scripted::new(|_, _| Some(b"no DNS".to_vec())).await;
    for error in [
        ask(garbled.address, "shop.weft.app").await.unwrap_err(),
        ask_txt(garbled.address, "shop.weft.app").await.unwrap_err(),
    ] {
        assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{error}");
    }
    assert_eq!(garbled.asked(), 2);
}
