//! What the adapters' headless runs have in common: reading a child's pipes and the JSON in a
//! reply.

use serde_json::Value;
use std::io::{BufReader, Read};
use std::thread::JoinHandle;

/// Read a pipe to its end on a thread of its own, so a child that fills it never stalls.
pub(super) fn drain<R: Read + Send + 'static>(r: R) -> JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = BufReader::new(r).read_to_end(&mut v);
        v
    })
}

/// A reply without the code fence it may be wrapped in.
pub(super) fn unfenced(text: &str) -> &str {
    let t = text.trim();
    t.strip_prefix("```json")
        .or_else(|| t.strip_prefix("```"))
        .map_or(t, |r| r.trim_end_matches("```").trim())
}

/// The JSON in a reply that may be wrapped in a code fence.
pub(super) fn json_in(text: &str) -> serde_json::Result<Value> {
    serde_json::from_str(unfenced(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_comes_out_of_a_fence_or_none() {
        assert_eq!(json_in("{\"a\":1}").unwrap()["a"], 1);
        assert_eq!(json_in("```json\n{\"a\":2}\n```").unwrap()["a"], 2);
        assert_eq!(json_in("```\n{\"a\":3}\n```\n").unwrap()["a"], 3);
        assert_eq!(json_in("  \n{\"a\":4}  ").unwrap()["a"], 4);
    }

    #[test]
    fn a_sentence_around_the_json_is_not_json() {
        assert!(json_in("Sure! {\"a\":1}").is_err());
        assert!(json_in("").is_err());
        assert_eq!(unfenced("Sure! {\"a\":1}"), "Sure! {\"a\":1}");
    }

    #[test]
    fn a_drained_pipe_gives_all_of_what_was_written() {
        let big = vec![b'x'; 1 << 20];
        assert_eq!(
            drain(std::io::Cursor::new(big.clone())).join().unwrap(),
            big
        );
        assert!(drain(std::io::empty()).join().unwrap().is_empty());
    }
}
