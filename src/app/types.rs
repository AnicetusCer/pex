// src/app/types.rs
use std::collections::HashMap;
use std::path::PathBuf;
use std::str::FromStr;
use std::time::SystemTime;

// ---- cross-thread messages / data ----
pub enum OwnedMsg {
    Info(String),
    Snapshot(String),
    Scheduled {
        result: Result<Box<super::scheduled::ScheduledIndex>, String>,
        fallback: bool,
    },
    RecordingUpdate(Box<super::scheduled::ScheduledIndex>, u64),
    RecordingError(String),
    Done(Box<OwnedLibrary>),
    Error(String),
}

#[derive(Default)]
pub struct OwnedLibrary {
    pub(super) snapshot: Option<String>,
    pub(super) movies: Vec<OwnedMovie>,
    pub(super) by_guid: HashMap<String, OwnedCandidates>,
    pub(super) by_title: HashMap<String, OwnedCandidates>,
}

pub(super) struct OwnedMovie {
    pub title: String,
    pub year: Option<i32>,
    pub path: String,
    pub quality: OwnedQuality,
    pub updated_at: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OwnedField {
    Guid,
    Title,
    OriginalTitle,
    Filename,
}

#[derive(Clone, Copy)]
pub(super) struct OwnedCandidate {
    pub movie: usize,
    pub field: OwnedField,
}

// Most lookup keys identify exactly one movie. Allocate a list only for collisions.
pub(super) enum OwnedCandidates {
    One(OwnedCandidate),
    Several(Vec<OwnedCandidate>),
}

impl OwnedCandidates {
    pub fn add(index: &mut HashMap<String, Self>, key: String, candidate: OwnedCandidate) {
        index
            .entry(key)
            .and_modify(|entry| match entry {
                Self::One(first) => *entry = Self::Several(vec![*first, candidate]),
                Self::Several(all) => all.push(candidate),
            })
            .or_insert(Self::One(candidate));
    }

    pub fn as_slice(&self) -> &[OwnedCandidate] {
        match self {
            Self::One(movie) => std::slice::from_ref(movie),
            Self::Several(movies) => movies,
        }
    }
}

#[derive(Clone, Debug)]
pub struct PrepItem {
    pub airing_quality: AiringQuality,
    pub film_key: String,
    pub movie_subscription_id: Option<i64>,
    pub title: String,
    pub thumb_url: String,
    pub key: String,
    pub cached_path: Option<PathBuf>,
    pub begins_at: Option<i64>,
    pub ends_at: Option<i64>,
    pub year: Option<i32>,
    pub tags_genre: Option<String>,
    pub channel_call_sign: Option<String>,
    pub channel_title: Option<String>,
    pub channel_thumb: Option<String>,
    pub guide_channel: super::scheduled::GuideChannel,
    pub guid: Option<String>,
    pub summary: Option<String>,
    pub audience_rating: Option<f32>,
    pub critic_rating: Option<f32>,
}

pub enum PrepMsg {
    Info(String),
    Done(Vec<PrepItem>),
    Error(String),
}

pub struct PrefetchDone {
    pub row_indices: Vec<usize>,
    pub result: Result<PathBuf, String>,
}

// ---- app phases / states ----
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Prefetching,
    Ready,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BootPhase {
    Starting,
    CheckingNew, // phase 2
    Caching,     // phase 3
    Ready,       // phase 4
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PosterState {
    Pending, // queued or downloading
    Cached,  // file present on disk (ready to upload)
    Failed,  // permanent failure
}

// ---- UI controls ----
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DayRange {
    Two,
    Four,
    Five,
    Seven,
    Fourteen,
}

impl DayRange {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Two => "2",
            Self::Four => "4",
            Self::Five => "5",
            Self::Seven => "7",
            Self::Fourteen => "14",
        }
    }

    pub const fn max_bucket(self, now_bucket: i64) -> Option<i64> {
        match self {
            Self::Two => Some(now_bucket + 2),
            Self::Four => Some(now_bucket + 4),
            Self::Five => Some(now_bucket + 5),
            Self::Seven => Some(now_bucket + 7),
            Self::Fourteen => Some(now_bucket + 14),
        }
    }
}

impl FromStr for DayRange {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "2" => Ok(Self::Two),
            "4" => Ok(Self::Four),
            "5" => Ok(Self::Five),
            "7" => Ok(Self::Seven),
            "14" => Ok(Self::Fourteen),
            _ => Err(()),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SortKey {
    Time,
    Title,
    Channel,
    Genre,
}

impl SortKey {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Time => "time",
            Self::Title => "title",
            Self::Channel => "channel",
            Self::Genre => "genre",
        }
    }
}

impl FromStr for SortKey {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "time" => Ok(Self::Time),
            "title" => Ok(Self::Title),
            "channel" => Ok(Self::Channel),
            "genre" => Ok(Self::Genre),
            _ => Err(()),
        }
    }
}

// ---- core row backing each grid card ----
pub struct PosterRow {
    pub film_key: String,
    pub movie_subscription_id: Option<i64>,
    pub title: String,
    pub url: String,
    pub key: String,
    pub airing: Option<SystemTime>,
    pub airing_end: Option<SystemTime>,
    pub year: Option<i32>,
    pub channel: Option<String>,
    pub channel_raw: Option<String>,
    pub channel_title: Option<String>,
    pub channel_thumb: Option<String>,
    pub guide_channel: super::scheduled::GuideChannel,
    pub genres: Vec<String>,
    pub guid: Option<String>,
    pub summary: Option<String>,
    pub audience_rating: Option<f32>,
    pub critic_rating: Option<f32>,
    pub path: Option<PathBuf>,
    pub state: PosterState,
    pub owned: bool,
    pub owned_modified: Option<u64>,
    pub owned_quality: OwnedQuality,
    pub airing_quality: AiringQuality,
    pub scheduled: super::scheduled::RecordingStatus,
}

// With several possible copies, one HD match is enough to suppress an upgrade.
// An upgrade requires SD quality for every matching copy.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    serde::Deserialize,
    serde::Serialize,
)]
#[serde(rename_all = "lowercase")]
pub enum OwnedQuality {
    Sd,
    #[default]
    Unknown,
    Hd,
}

impl PosterRow {
    pub(super) fn on_air_at(&self, now: SystemTime) -> bool {
        matches!((self.airing, self.airing_end), (Some(start), Some(end)) if start <= now && now < end)
    }

    // An open guide can outlive a booking. Expire its badge without another Plex read.
    pub(super) fn recording_at(&self, now: SystemTime) -> super::scheduled::RecordingStatus {
        if self.airing_end.is_some_and(|end| end <= now) {
            super::scheduled::RecordingStatus::None
        } else {
            self.scheduled
        }
    }

    pub(super) fn hd_upgrade(&self) -> bool {
        self.owned
            && self.owned_quality == OwnedQuality::Sd
            && self.airing_quality == AiringQuality::Hd
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiringQuality {
    Hd,
    Sd,
    Unknown,
}

impl AiringQuality {
    pub(super) const fn label(self) -> Option<&'static str> {
        match self {
            Self::Hd => Some("Airing HD"),
            Self::Sd => Some("Airing SD"),
            Self::Unknown => None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum RatingState {
    Idle,
    Pending,
    Success(String),
    NotFound,
    KeyRejected,
    Error(String),
}

#[derive(Clone, Debug)]
pub struct RatingMsg {
    pub key: String,
    pub state: RatingState,
}
