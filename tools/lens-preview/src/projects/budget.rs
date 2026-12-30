//! A month's budget from a project's own past, and when to warn.
//!
//! The rule: the last four weeks before the 1st, scaled to the month, plus a
//! quarter, rounded up. It is set on the 1st and held, since a budget that
//! moved with the spend could never be passed. It is looked at once more, on
//! the 15th, and then it can only come down: one big month would else leave a
//! budget that says nothing. A project that is new, or starts again after four
//! quiet weeks, gets one on its eighth day.

use std::collections::BTreeMap;

/// Dollars by day number.
pub(crate) type Spend = BTreeMap<i64, f64>;

const WEEKS: i64 = 28;
const FIRST: i64 = 7;
const ROOM: f64 = 1.25;
const PACE: i64 = 14;
/// The days before the second look, and how little of the budget's own pace
/// brings it down. At a half, a steady project with an uneven fortnight would
/// often be brought down too.
const LOOK: i64 = 14;
const LITTLE: f64 = 0.25;
/// Where warnings start until the person says otherwise.
pub(crate) const LEVELS: [u32; 2] = [80, 100];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Budget {
    /// Dollars, and the day they were set on.
    Set(f64, i64),
    /// Brought down on that day, from the dollars set on the 1st.
    Lowered(f64, i64, f64),
    /// New: the day its budget comes.
    Comes(i64),
    /// Nothing for four weeks.
    Quiet,
}

/// A calendar month: its first day and the next one's.
#[derive(Clone, Copy)]
pub(crate) struct Month {
    pub(crate) first: i64,
    pub(crate) next: i64,
}

pub(crate) fn sum(spend: &Spend, from: i64, to: i64) -> f64 {
    match from < to {
        // Rust adds up nothing to -0.0, which the page would show.
        true => spend.range(from..to).map(|d| d.1).sum::<f64>() + 0.0,
        false => 0.0,
    }
}

fn round_up(usd: f64) -> f64 {
    let step = match usd {
        _ if usd < 20.0 => 1.0,
        _ if usd < 100.0 => 5.0,
        _ if usd < 1000.0 => 10.0,
        _ => 100.0,
    };
    (usd / step).ceil() * step
}

/// The first day of the stretch of use that is going on before `day`: the
/// first spend with nothing in the four weeks before it. None when the last
/// four weeks had none.
fn began(spend: &Spend, day: i64) -> Option<i64> {
    let (mut first, mut last) = (None, i64::MIN / 2);
    for (&d, _) in spend.range(..day).filter(|d| *d.1 > 0.0) {
        if d - last > WEEKS {
            first = Some(d);
        }
        last = d;
    }
    first.filter(|_| day - last <= WEEKS)
}

/// The budget in force on `today`, from days before the one it was set on.
pub(crate) fn budget(spend: &Spend, month: Month, today: i64) -> Budget {
    let first = month.first;
    if let Some(start) = began(spend, first).filter(|start| first - start >= FIRST) {
        let days = (first - start).min(WEEKS);
        let pace = sum(spend, first - days, first) / days as f64;
        let whole = (month.next - first) as f64;
        let set = round_up(pace * whole * ROOM);
        let look = first + LOOK;
        let so_far = sum(spend, first, look);
        if today < look || so_far >= pace * LOOK as f64 * LITTLE {
            return Budget::Set(set, first);
        }
        if so_far > 0.0 {
            let usd = round_up(so_far / LOOK as f64 * whole * ROOM);
            // Rounding can bring a small one back to where it was.
            return match usd < set {
                true => Budget::Lowered(usd, look, set),
                false => Budget::Set(set, first),
            };
        }
        // It stopped. If it starts again this month, it starts as new.
        let again = spend.range(look..=today).find(|d| *d.1 > 0.0);
        return again.map_or(Budget::Quiet, |(&start, _)| new(spend, month, start, today));
    }
    // Today counts as a day of use, but not yet as a day of the first week.
    match began(spend, today + 1) {
        Some(start) => new(spend, month, start, today),
        None => Budget::Quiet,
    }
}

/// The budget of a project whose use began on `start`: from its first week,
/// for what is left of the month.
fn new(spend: &Spend, month: Month, start: i64, today: i64) -> Budget {
    let set = start + FIRST;
    if today < set {
        return Budget::Comes(set);
    }
    let pace = sum(spend, start, set) / FIRST as f64;
    let rest = pace * (month.next - set) as f64 * ROOM;
    Budget::Set(round_up(sum(spend, month.first, set) + rest), set)
}

/// Where the month is heading: what is spent, and the rest of it at the pace
/// of the last two weeks. None on a project's first day.
pub(crate) fn heading(spend: &Spend, month: Month, today: i64) -> Option<f64> {
    let start = began(spend, today + 1)?.max(today - PACE);
    let days = today - start;
    let pace = (days > 0).then(|| sum(spend, start, today) / days as f64)?;
    let now = sum(spend, today, today + 1).max(pace);
    let left = (month.next - today - 1) as f64;
    Some(sum(spend, month.first, today) + now + pace * left)
}

/// The highest percentage passed.
pub(crate) fn passed(spent: f64, budget: f64, levels: &[u32]) -> Option<u32> {
    let reached = |l: &&u32| spent * 100.0 >= budget * f64::from(**l);
    levels.iter().filter(reached).max().copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up June, with day 0 its first.
    const JUNE: Month = Month { first: 0, next: 30 };

    fn days(from: i64, to: i64, usd: f64) -> Spend {
        (from..to).map(|d| (d, usd)).collect()
    }

    #[test]
    fn a_steady_project_gets_four_weeks_and_a_quarter() {
        // $2 a day: $60 a month, and a quarter more is $75.
        let mut spend = days(-60, 5, 2.0);
        assert_eq!(budget(&spend, JUNE, 4), Budget::Set(75.0, 0));
        // Held all month: what this month brings doesn't move it.
        spend.insert(4, 500.0);
        assert_eq!(budget(&spend, JUNE, 29), Budget::Set(75.0, 0));
    }

    #[test]
    fn a_project_younger_than_four_weeks_is_scaled_by_its_own_days() {
        let spend = days(-10, 3, 2.0);
        assert_eq!(budget(&spend, JUNE, 2), Budget::Set(75.0, 0));
    }

    #[test]
    fn a_new_project_gets_its_budget_on_day_eight() {
        let spend = days(4, 30, 2.0);
        assert_eq!(budget(&spend, JUNE, 4), Budget::Comes(11));
        assert_eq!(budget(&spend, JUNE, 10), Budget::Comes(11));
        // $14 in its first week, and 19 days more at $2 with a quarter.
        assert_eq!(budget(&spend, JUNE, 11), Budget::Set(65.0, 11));
        assert_eq!(budget(&spend, JUNE, 29), Budget::Set(65.0, 11));
    }

    // One big month before must not leave a budget that nothing can reach.
    #[test]
    fn a_budget_comes_down_once_when_the_spend_has_dropped() {
        let mut spend = days(-28, 0, 40.0);
        spend.extend(days(0, 30, 2.0));
        assert_eq!(budget(&spend, JUNE, 13), Budget::Set(1500.0, 0));
        // $28 in its first 14 days is $60 a month, and a quarter more is $75.
        let down = Budget::Lowered(75.0, 14, 1500.0);
        assert_eq!(budget(&spend, JUNE, 14), down);
        // From then on it is held, so that it can be passed.
        spend.insert(20, 500.0);
        assert_eq!(budget(&spend, JUNE, 29), down);
    }

    #[test]
    fn a_slower_fortnight_or_a_busier_one_leaves_the_budget() {
        let mut slow = days(-28, 0, 2.0);
        slow.extend(days(0, 30, 0.6));
        assert_eq!(budget(&slow, JUNE, 20), Budget::Set(75.0, 0));
        let mut busy = days(-28, 0, 2.0);
        busy.extend(days(0, 30, 9.0));
        assert_eq!(budget(&busy, JUNE, 20), Budget::Set(75.0, 0));
    }

    #[test]
    fn a_project_that_stopped_has_no_budget_until_it_starts_again() {
        let mut spend = days(-28, 0, 40.0);
        assert_eq!(budget(&spend, JUNE, 13), Budget::Set(1500.0, 0));
        assert_eq!(budget(&spend, JUNE, 14), Budget::Quiet);
        spend.extend(days(16, 30, 2.0));
        assert_eq!(budget(&spend, JUNE, 16), Budget::Comes(23));
        // $14 in its first week, and 7 days more at $2 with a quarter.
        assert_eq!(budget(&spend, JUNE, 23), Budget::Set(35.0, 23));
    }

    #[test]
    fn four_quiet_weeks_make_it_quiet_and_then_new() {
        let mut spend = days(-90, -40, 9.0);
        assert_eq!(budget(&spend, JUNE, 5), Budget::Quiet);
        spend.insert(5, 1.0);
        assert_eq!(budget(&spend, JUNE, 5), Budget::Comes(12));
        assert_eq!(budget(&Spend::new(), JUNE, 5), Budget::Quiet);
    }

    #[test]
    fn a_month_without_spend_is_a_plain_zero() {
        let none = sum(&days(-5, -2, 1.0), 0, 30);
        assert!(none == 0.0 && none.is_sign_positive());
    }

    #[test]
    fn heading_goes_on_at_the_pace_of_two_weeks() {
        let spend = days(-60, 11, 2.0);
        assert_eq!(heading(&spend, JUNE, 10), Some(60.0));
        // A big day counts as itself, not as every day to come.
        let mut spike = spend.clone();
        spike.insert(10, 40.0);
        assert_eq!(heading(&spike, JUNE, 10), Some(98.0));
        // By its first day nothing says where it is heading.
        assert_eq!(heading(&days(10, 11, 5.0), JUNE, 10), None);
        // Its second day has a pace.
        assert_eq!(heading(&days(9, 11, 5.0), JUNE, 10), Some(105.0));
    }

    #[test]
    fn a_level_is_passed_when_it_is_reached() {
        assert_eq!(passed(79.9, 100.0, &LEVELS), None);
        assert_eq!(passed(80.0, 100.0, &LEVELS), Some(80));
        assert_eq!(passed(250.0, 100.0, &LEVELS), Some(100));
        assert_eq!(passed(250.0, 100.0, &[]), None);
    }
}
