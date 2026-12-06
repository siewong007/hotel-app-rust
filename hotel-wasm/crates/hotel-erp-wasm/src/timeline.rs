use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::pricing::{format_days_to_ymd, parse_ymd_days};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineRoomInput {
    pub id: String,
    pub room_number: String,
    pub status: Option<String>,
    pub reserved_start_date: Option<String>,
    pub reserved_end_date: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineBookingInput {
    pub id: String,
    pub room_id: String,
    pub room_number: Option<String>,
    pub check_in_date: String,
    pub check_out_date: String,
    pub status: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineLayoutInput {
    pub rooms: Vec<TimelineRoomInput>,
    pub bookings: Vec<TimelineBookingInput>,
    pub start_date_ymd: String,
    pub days_to_show: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TimelineBarOutput {
    pub id: String,
    pub start_col: i64,
    pub end_col: i64,
    pub lane: usize,
    pub is_synthetic: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TimelineSyntheticBooking {
    pub id: String,
    pub room_id: String,
    pub check_in_date: String,
    pub check_out_date: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TimelineRoomLayoutOutput {
    pub room_id: String,
    pub lane_count: usize,
    pub bars: Vec<TimelineBarOutput>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TimelineAgendaOutput {
    pub arriving_ids: Vec<String>,
    pub departing_ids: Vec<String>,
    pub staying_ids: Vec<String>,
    pub vacant_room_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TimelineLayoutOutput {
    pub synthetic_bookings: Vec<TimelineSyntheticBooking>,
    pub room_layouts: Vec<TimelineRoomLayoutOutput>,
    pub agenda: TimelineAgendaOutput,
}

#[inline]
fn is_in_house_status(status: &str) -> bool {
    matches!(status, "checked_in" | "auto_checked_in" | "occupied")
}

#[inline]
fn is_terminal_hidden_status(status: &str) -> bool {
    matches!(status, "checked_out" | "voided")
}

fn compare_room_numbers_numeric(a: &str, b: &str) -> std::cmp::Ordering {
    match (a.trim().parse::<i64>(), b.trim().parse::<i64>()) {
        (Ok(na), Ok(nb)) => na.cmp(&nb).then_with(|| a.cmp(b)),
        _ => a.cmp(b),
    }
}

pub fn layout_reservation_timeline(
    input: &TimelineLayoutInput,
) -> Result<TimelineLayoutOutput, String> {
    let start_day = parse_ymd_days(&input.start_date_ymd)
        .ok_or_else(|| format!("invalid startDateYmd: {}", input.start_date_ymd))?;
    let days_to_show = input.days_to_show.max(1);
    let end_day = start_day + days_to_show;
    let end_date_ymd = format_days_to_ymd(end_day);

    let mut room_number_by_id: HashMap<&str, &str> = HashMap::with_capacity(input.rooms.len());
    for r in &input.rooms {
        room_number_by_id.insert(r.id.as_str(), r.room_number.as_str());
    }

    struct BookingNorm {
        id: String,
        room_id: String,
        room_number: String,
        status: String,
        ci_day: Option<i64>,
        co_day: Option<i64>,
        is_synthetic: bool,
    }

    let mut by_room: HashMap<String, Vec<BookingNorm>> = HashMap::with_capacity(input.rooms.len());
    let mut rooms_with_bookings: HashSet<String> = HashSet::with_capacity(input.rooms.len());

    for b in &input.bookings {
        if is_terminal_hidden_status(&b.status) {
            continue;
        }
        let ci_day = parse_ymd_days(&b.check_in_date);
        let co_day = parse_ymd_days(&b.check_out_date);
        let in_house = matches!(b.status.as_str(), "checked_in" | "auto_checked_in");
        let overlaps_window = match (ci_day, co_day) {
            (Some(ci), Some(co)) => ci <= end_day && co >= start_day,
            _ => false,
        };
        if !in_house && !overlaps_window {
            continue;
        }
        rooms_with_bookings.insert(b.room_id.clone());
        let room_num = room_number_by_id
            .get(b.room_id.as_str())
            .copied()
            .or(b.room_number.as_deref())
            .unwrap_or("")
            .to_string();
        by_room
            .entry(b.room_id.clone())
            .or_default()
            .push(BookingNorm {
                id: b.id.clone(),
                room_id: b.room_id.clone(),
                room_number: room_num,
                status: b.status.clone(),
                ci_day,
                co_day,
                is_synthetic: false,
            });
    }

    let mut synthetic_bookings = Vec::new();
    for r in &input.rooms {
        if rooms_with_bookings.contains(&r.id) {
            continue;
        }
        if let Some(status) = r.status.as_deref()
            && matches!(status, "occupied" | "checked_in")
        {
            let ci_str = r
                .reserved_start_date
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or(&input.start_date_ymd)
                .to_string();
            let co_str = r
                .reserved_end_date
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or(&end_date_ymd)
                .to_string();
            let id = format!("synthetic-{}", r.id);
            let ci_day = parse_ymd_days(&ci_str);
            let co_day = parse_ymd_days(&co_str);

            synthetic_bookings.push(TimelineSyntheticBooking {
                id: id.clone(),
                room_id: r.id.clone(),
                check_in_date: ci_str,
                check_out_date: co_str,
                status: status.to_string(),
            });
            by_room.entry(r.id.clone()).or_default().push(BookingNorm {
                id,
                room_id: r.id.clone(),
                room_number: r.room_number.clone(),
                status: status.to_string(),
                ci_day,
                co_day,
                is_synthetic: true,
            });
        }
    }

    let mut arriving: Vec<(&str, String)> = Vec::new();
    let mut departing: Vec<(&str, String)> = Vec::new();
    let mut staying: Vec<(&str, String)> = Vec::new();
    let mut occupied_ids: HashSet<String> = HashSet::new();

    let mut room_layouts = Vec::with_capacity(input.rooms.len());
    for r in &input.rooms {
        let Some(entries) = by_room.get(&r.id) else {
            room_layouts.push(TimelineRoomLayoutOutput {
                room_id: r.id.clone(),
                lane_count: 1,
                bars: Vec::new(),
            });
            continue;
        };

        let mut visible: Vec<(i64, i64, String, bool)> = Vec::with_capacity(entries.len());
        for entry in entries {
            let ci = entry.ci_day;
            let co = entry.co_day;
            let occupies = is_in_house_status(&entry.status)
                || matches!((ci, co), (Some(c_in), Some(c_out)) if c_in <= start_day && start_day < c_out);
            if occupies {
                occupied_ids.insert(entry.room_id.clone());
            }
            if ci == Some(start_day) {
                arriving.push((entry.id.as_str(), entry.room_number.clone()));
            } else if co == Some(start_day) {
                departing.push((entry.id.as_str(), entry.room_number.clone()));
            } else if occupies {
                staying.push((entry.id.as_str(), entry.room_number.clone()));
            }

            if let (Some(c_in), Some(c_out)) = (ci, co) {
                let sc = (c_in - start_day).max(0);
                let mut ec = (c_out - start_day).min(days_to_show);
                if ec <= sc {
                    ec = days_to_show.min(sc + 1);
                }
                if ec - sc > 0 {
                    visible.push((sc, ec, entry.id.clone(), entry.is_synthetic));
                }
            }
        }

        visible.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| a.2.cmp(&b.2))
        });

        let mut lane_ends: Vec<i64> = Vec::new();
        let mut bars = Vec::with_capacity(visible.len());
        for (sc, ec, id, is_synthetic) in visible {
            let lane = if let Some(pos) = lane_ends.iter().position(|&end| sc >= end) {
                lane_ends[pos] = ec;
                pos
            } else {
                let idx = lane_ends.len();
                lane_ends.push(ec);
                idx
            };
            bars.push(TimelineBarOutput {
                id,
                start_col: sc,
                end_col: ec,
                lane,
                is_synthetic,
            });
        }

        room_layouts.push(TimelineRoomLayoutOutput {
            room_id: r.id.clone(),
            lane_count: lane_ends.len().max(1),
            bars,
        });
    }

    arriving.sort_by(|a, b| compare_room_numbers_numeric(&a.1, &b.1));
    departing.sort_by(|a, b| compare_room_numbers_numeric(&a.1, &b.1));
    staying.sort_by(|a, b| compare_room_numbers_numeric(&a.1, &b.1));

    let vacant_room_ids = input
        .rooms
        .iter()
        .filter(|r| !occupied_ids.contains(&r.id))
        .map(|r| r.id.clone())
        .collect();

    Ok(TimelineLayoutOutput {
        synthetic_bookings,
        room_layouts,
        agenda: TimelineAgendaOutput {
            arriving_ids: arriving.into_iter().map(|(id, _)| id.to_string()).collect(),
            departing_ids: departing
                .into_iter()
                .map(|(id, _)| id.to_string())
                .collect(),
            staying_ids: staying.into_iter().map(|(id, _)| id.to_string()).collect(),
            vacant_room_ids,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_overlapping_lanes_synthetic_rooms_and_agenda() {
        let out = layout_reservation_timeline(&TimelineLayoutInput {
            start_date_ymd: "2026-12-06".to_string(),
            days_to_show: 14,
            rooms: vec![
                TimelineRoomInput {
                    id: "1".into(),
                    room_number: "101".into(),
                    status: Some("available".into()),
                    reserved_start_date: None,
                    reserved_end_date: None,
                },
                TimelineRoomInput {
                    id: "2".into(),
                    room_number: "102".into(),
                    status: Some("occupied".into()),
                    reserved_start_date: Some("2026-12-05".into()),
                    reserved_end_date: Some("2026-12-08".into()),
                },
            ],
            bookings: vec![
                TimelineBookingInput {
                    id: "b1".into(),
                    room_id: "1".into(),
                    room_number: Some("101".into()),
                    check_in_date: "2026-12-06".into(),
                    check_out_date: "2026-12-09".into(),
                    status: "reserved".into(),
                },
                TimelineBookingInput {
                    id: "b2".into(),
                    room_id: "1".into(),
                    room_number: Some("101".into()),
                    check_in_date: "2026-12-07".into(),
                    check_out_date: "2026-12-10".into(),
                    status: "confirmed".into(),
                },
                TimelineBookingInput {
                    id: "b3".into(),
                    room_id: "1".into(),
                    room_number: Some("101".into()),
                    check_in_date: "2026-12-09".into(),
                    check_out_date: "2026-12-11".into(),
                    status: "confirmed".into(),
                },
            ],
        })
        .expect("layout ok");

        assert_eq!(out.room_layouts[0].lane_count, 2);
        assert_eq!(out.room_layouts[0].bars[0].lane, 0);
        assert_eq!(out.room_layouts[0].bars[1].lane, 1);
        assert_eq!(out.room_layouts[0].bars[2].lane, 0);
        assert_eq!(out.synthetic_bookings.len(), 1);
        assert_eq!(out.synthetic_bookings[0].id, "synthetic-2");
        assert_eq!(out.agenda.arriving_ids, vec!["b1"]);
        assert_eq!(out.agenda.staying_ids, vec!["synthetic-2"]);
        assert!(out.agenda.vacant_room_ids.is_empty());
    }
}
