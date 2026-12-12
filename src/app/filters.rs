// src/app/filters.rs
use chrono::{NaiveDate, TimeZone, Utc};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::SystemTime;

use super::SortKey;

pub(crate) const OWNED_BEFORE_CUTOFF_DEFAULT_STR: &str = "2022-12-25";
pub(crate) const OWNED_BEFORE_CUTOFF_DEFAULT_TS: u64 = 1_671_926_400; // 2022-12-25 00:00:00 UTC

pub(crate) fn parse_owned_cutoff(input: &str) -> Option<u64> {
    let date = NaiveDate::parse_from_str(input.trim(), "%Y-%m-%d").ok()?;
    let dt = date.and_hms_opt(0, 0, 0)?;
    Some(Utc.from_utc_datetime(&dt).timestamp().max(0) as u64)
}

pub(super) struct FilteredGuide {
    pub(super) days: Vec<(i64, Vec<usize>)>,
    pub(super) scheduled_elsewhere: HashMap<usize, super::scheduled::RecordingStatus>,
}

impl crate::app::PexApp {
    pub(super) fn filtered_guide(&self) -> FilteredGuide {
        self.filtered_guide_at(SystemTime::now())
    }

    /// Keep a booked showing on its card while it airs. Otherwise prefer the
    /// next showing, then the most recent one, within the current filters.
    pub(super) fn filtered_guide_at(&self, now: SystemTime) -> FilteredGuide {
        let mut films = HashMap::new();
        for (idx, starts) in self.matching_airings(now, None) {
            let row = &self.rows[idx];
            let distance = starts
                .duration_since(now)
                .unwrap_or_else(|past| past.duration());
            let recording = row.recording_at(now);
            let active = row.on_air_at(now) && recording != super::scheduled::RecordingStatus::None;
            let rank = (!active, starts < now, distance, idx, starts);
            let (best, scheduled) = films
                .entry(row.film_key.as_str())
                .or_insert((rank, super::scheduled::RecordingStatus::None));
            *best = (*best).min(rank);
            *scheduled = (*scheduled).max(recording);
        }

        let mut days = BTreeMap::<i64, Vec<usize>>::new();
        let mut scheduled_elsewhere = HashMap::new();
        for ((_, _, _, idx, starts), scheduled) in films.into_values() {
            let row = &self.rows[idx];
            let day = crate::app::utils::day_bucket(starts);
            days.entry(day).or_default().push(idx);
            if scheduled > row.recording_at(now) {
                scheduled_elsewhere.insert(idx, scheduled);
            }
        }
        for idxs in days.values_mut() {
            self.sort_intra_day(idxs);
        }
        FilteredGuide {
            days: days.into_iter().collect(),
            scheduled_elsewhere,
        }
    }

    pub(super) fn filtered_showings_for(&self, idx: usize) -> Vec<usize> {
        let Some(row) = self.rows.get(idx) else {
            return Vec::new();
        };
        let mut airings: Vec<_> = self
            .matching_airings(SystemTime::now(), Some(&row.film_key))
            .collect();
        airings.sort_unstable_by_key(|&(idx, starts)| (starts, idx));
        airings.into_iter().map(|(idx, _)| idx).collect()
    }

    fn matching_airings<'a>(
        &'a self,
        now: SystemTime,
        film: Option<&'a str>,
    ) -> impl Iterator<Item = (usize, SystemTime)> + 'a {
        let today = crate::app::utils::day_bucket(now);
        let end = self.current_range.max_bucket(today);
        let query = self.search_query.trim().to_lowercase();
        self.rows.iter().enumerate().filter_map(move |(idx, row)| {
            if film.is_some_and(|key| key != row.film_key) {
                return None;
            }
            let starts = row.airing?;
            let day = crate::app::utils::day_bucket(starts);
            if (day < today && !row.on_air_at(now)) || end.is_some_and(|end| day >= end) {
                return None;
            }
            if !query.is_empty() && !row.title.to_lowercase().contains(&query) {
                return None;
            }
            if !self.selected_channels.is_empty()
                && !row
                    .channel_raw
                    .as_ref()
                    .is_some_and(|channel| self.selected_channels.contains(channel))
            {
                return None;
            }
            if !self.selected_genres.is_empty()
                && !row
                    .genres
                    .iter()
                    .any(|genre| self.selected_genres.contains(genre))
            {
                return None;
            }
            if !self.selected_decades.is_empty()
                && !row
                    .year
                    .is_some_and(|year| self.selected_decades.contains(&(year / 10 * 10)))
            {
                return None;
            }
            let hd = row.airing_quality == super::types::AiringQuality::Hd;
            if self.filter_hd_only && !hd {
                return None;
            }
            if self.hide_owned && row.owned && !row.hd_upgrade() {
                return None;
            }
            if self.filter_owned_before_cutoff
                && !(row.owned
                    && row
                        .owned_modified
                        .is_some_and(|ts| ts < self.owned_before_cutoff_ts))
            {
                return None;
            }
            Some((idx, starts))
        })
    }

    pub(crate) fn available_decades(&self) -> Vec<i32> {
        let mut decades: BTreeSet<i32> = BTreeSet::new();
        for row in &self.rows {
            if let Some(year) = row.year {
                decades.insert((year / 10) * 10);
            }
        }
        decades.into_iter().collect()
    }

    /// Sort a day's indices according to the current SortKey.
    fn sort_intra_day(&self, idxs: &mut [usize]) {
        idxs.sort_unstable_by(|&a, &b| {
            let (left, right) = (&self.rows[a], &self.rows[b]);
            let primary = match self.sort_key {
                SortKey::Time => left.airing.cmp(&right.airing),
                SortKey::Channel => left
                    .channel
                    .as_deref()
                    .unwrap_or("")
                    .cmp(right.channel.as_deref().unwrap_or("")),
                SortKey::Genre => left.genres.first().cmp(&right.genres.first()),
                SortKey::Title => std::cmp::Ordering::Equal,
            };
            // Keep ties deterministic even when the grouping map changes its iteration order.
            let order = primary
                .then_with(|| left.title.cmp(&right.title))
                .then(a.cmp(&b));
            if self.sort_desc {
                order.reverse()
            } else {
                order
            }
        });
    }
}
