//! The multiple-choice questions an agent asked and how each ended.

/// How a multiple-choice question the agent asked ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskedStatus {
    /// You picked an answer.
    Answered,
    /// You turned the question down.
    Declined,
    /// No answer is in the transcript.
    Open,
}

impl AskedStatus {
    /// The word stored with the question.
    pub fn as_str(self) -> &'static str {
        match self {
            AskedStatus::Answered => "answered",
            AskedStatus::Declined => "declined",
            AskedStatus::Open => "open",
        }
    }

    /// The status a stored word names; None for a word this version does not know.
    pub fn parse(word: &str) -> Option<AskedStatus> {
        [
            AskedStatus::Answered,
            AskedStatus::Declined,
            AskedStatus::Open,
        ]
        .into_iter()
        .find(|s| s.as_str() == word)
    }
}

/// One question of a multiple-choice question the agent asked, and what you answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    /// `<tool call id>:<index of the question>`: the same on every read of the transcript.
    pub key: String,
    /// When the question was asked, Unix ms. When the question's own line was not part of the
    /// read (an answer that came after the read that saw it was lost), the time of the answer.
    pub ts: i64,
    /// When you answered or turned it down, Unix ms; None while it is open.
    pub answered_at: Option<i64>,
    pub question: String,
    /// The short label the agent gave the question.
    pub header: String,
    /// What you picked: several when the question allowed more than one.
    pub answers: Vec<String>,
    /// What you typed beside the pick, if anything.
    pub note: Option<String>,
    pub status: AskedStatus,
}
