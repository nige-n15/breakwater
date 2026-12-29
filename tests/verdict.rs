//! Trying settings on past prices, and what it is fair to say afterwards. Every price here is made up.

use std::collections::HashMap;

use app::models::Rules;
use app::trading::history::Candle;
use app::trading::past::{self, Market, Past};
use app::trading::plan::Coin;
use app::trading::verdict::{Answer, Verdict, judge};
use app::trading::{DAY, SCALE};
use laravel::testing::prelude::*;

const HOUR: i64 = 3_600;
const START: i64 = 400 * SCALE;
/// Hundredths of a percent.
const FEE: i64 = 80;
/// 1 January 2016.
const EPOCH: i64 = 1_451_606_400;

/// Buys whenever the price isn't below its average, and sells only at a 10% gain or a 10% loss.
fn simple() -> Rules {
    Rules {
        above_average: Some(0),
        calm: None,
        greed: None,
        below_average: None,
        trail: None,
        take_profit: Some(10),
        stop_loss: 10,
        max_loss: 1_000,
        second_look: false,
        ..Rules::cautious("GBP".into())
    }
}

fn coin(code: &str) -> Coin {
    Coin {
        code: code.into(),
        name: code.into(),
        currency: "GBP".into(),
        pair: code.into(),
        open: true,
        decimals: 2,
        lot_decimals: 8,
        min_units: 5_000,
        min_cost: SCALE / 2,
        bid: 0,
        ask: 0,
        rate: SCALE,
        closes: Vec::new(),
        worth: 0,
        free: 0,
        held: None,
        held_back: None,
    }
}

fn candle(start: i64, [open, high, low, close]: [i64; 4]) -> Candle {
    Candle {
        start,
        open: open * SCALE,
        high: high * SCALE,
        low: low * SCALE,
        close: close * SCALE,
    }
}

/// 200 days at £100 to work out averages from, 20 days more, one day of these hours, then 40 days at one price.
fn then(hours: &[[i64; 4]], after: i64) -> Market {
    let day = |day: i64, price| candle(day * DAY, [price; 4]);
    let last = |start: i64| (start..24).map(|hour| candle(220 * DAY + hour * HOUR, [hours[hours.len() - 1][3]; 4]));
    Market {
        coin: coin("XBT"),
        daily: (0..220)
            .map(|at| day(at, 100))
            .chain((221..261).map(|at| day(at, after)))
            .collect(),
        hourly: hours
            .iter()
            .zip(0..)
            .map(|(prices, hour)| candle(220 * DAY + hour * HOUR, *prices))
            .chain(last(hours.len() as i64))
            .collect(),
    }
}

fn run(rules: &Rules, markets: &[Market]) -> Past {
    past::run(rules, markets, &HashMap::new(), START, None, FEE)
        .unwrap()
        .unwrap()
}

/// What £10 of a coin makes, bought just above £100 and sold just below this price. 0.8% each way.
fn made(sold: f64) -> f64 {
    let coins = 10.0 / (1.008 * 100.6);
    // The most it may pay is rounded up to a penny.
    coins * (sold * 0.998 * 0.992 - 100.1 * 1.008)
}

fn close(amount: i64, pounds: f64) -> bool {
    (amount as f64 / SCALE as f64 - pounds).abs() < 0.01
}

#[laravel::test]
async fn a_stop_touched_during_an_hour_fills_there_or_worse(_app: Application) -> laravel::Result<()> {
    // Never buys again, being below the average.
    let result = run(&simple(), &[then(&[[100, 100, 85, 100]], 90)]);
    assert!(close(result.made, made(90.09)), "{result:?}");
    assert_eq!((result.trades, result.good, result.by_hour), (1, 0, false));

    // It opened below the stop, so that is all there was.
    let result = run(&simple(), &[then(&[[70, 75, 65, 72]], 72)]);
    assert!(close(result.made, made(70.0)), "{result:?}");
    Ok(())
}

#[laravel::test]
async fn the_stop_comes_first_when_an_hour_touches_both(_app: Application) -> laravel::Result<()> {
    let both = run(&simple(), &[then(&[[100, 130, 85, 90]], 90)]);
    assert!(close(both.made, made(90.09)), "{both:?}");
    // The next hour is soon enough for the gain.
    let gain = run(&simple(), &[then(&[[100, 100, 95, 99], [99, 130, 96, 96]], 90)]);
    assert!(close(gain.made, made(110.11)), "{gain:?}");
    Ok(())
}

#[laravel::test]
async fn a_new_high_only_raises_the_stop_for_later(_app: Application) -> laravel::Result<()> {
    let trailing = Rules {
        trail: Some(5),
        take_profit: None,
        ..simple()
    };
    // Nobody knows whether £97 came before £120. Selling at £114 would be a kind guess.
    let result = run(&trailing, &[then(&[[100, 120, 97, 118]], 118)]);
    assert_eq!((result.trades, result.still_open), (0, 1));
    let result = run(&trailing, &[then(&[[100, 120, 97, 118], [118, 118, 90, 90]], 90)]);
    assert!(close(result.made, made(114.0)), "{result:?}");
    // It finished lower, so it certainly fell past £114 after the high.
    let result = run(&trailing, &[then(&[[100, 120, 97, 97], [97, 97, 90, 90]], 90)]);
    assert!(close(result.made, made(114.0)), "{result:?}");
    Ok(())
}

#[laravel::test]
async fn open_trades_count_as_if_they_were_sold(_app: Application) -> laravel::Result<()> {
    let result = run(&simple(), &[then(&[[100; 4]], 100)]);
    assert_eq!((result.trades, result.still_open), (0, 1));
    assert!(close(result.made, made(100.0)), "{result:?}");
    assert!(close(result.worst_fall, -result.made as f64 / SCALE as f64));
    Ok(())
}

#[laravel::test]
async fn short_waits_and_the_limit_for_a_day_both_count(_app: Application) -> laravel::Result<()> {
    // Every hour touches the gain and comes back.
    let busy = |wait_hours, most_a_day| {
        let rules = Rules {
            wait_hours,
            most_a_day,
            ..simple()
        };
        run(&rules, &[then(&[[101, 130, 101, 101]; 24], 90)]).trades
    };
    assert!(busy(1, 1_000) > busy(6, 1_000) && busy(6, 1_000) > busy(24, 1_000));
    assert!(busy(1, 30) < busy(1, 1_000), "it bought more than £30 in a day");
    assert!(busy(1, 30) >= 3);
    Ok(())
}

#[laravel::test]
async fn counts_the_days_it_could_have_bought(_app: Application) -> laravel::Result<()> {
    // Days 210 to 212 are missing. It falls 6% on day 230, and the highest of 30 finishes forgets that 30 days later.
    let gaps = |day: &i64| !(210..213).contains(day);
    let price = |day| if day < 230 { 100 * SCALE } else { 94 * SCALE };
    let fallen = || Market::from_closes(coin("XBT"), (0..270).filter(gaps).map(|day| (day * DAY, price(day))));
    let count = |rules: &Rules, markets: &[Market]| past::chances(rules, markets, &HashMap::new(), FEE);

    // The average starts at £100 and reaches £94 on the 20th day after the fall.
    let both = Rules {
        average_days: 20,
        dip: Some(5),
        ..simple()
    };
    let found = count(&both, &[fallen()])?.unwrap();
    assert_eq!((found.days, found.together, found.buys), (67, 10, 10));
    assert_eq!(found.each, [("above_average", 47), ("dip", 30)]);

    // Either is enough.
    let any = Rules {
        buy_needs: Some(1),
        ..both.clone()
    };
    assert_eq!(count(&any, &[fallen()])?.unwrap().together, 67);

    // £94 is more than 1% below the average for the first 17 days, so it would have sold again at once.
    let dips = Rules {
        above_average: None,
        below_average: Some(1),
        ..both.clone()
    };
    let found = count(&dips, &[fallen()])?.unwrap();
    assert_eq!((found.each, found.together, found.buys), (vec![("dip", 30)], 30, 13));

    // Another coin at one price fills the gaps. One that is too new for an average changes nothing.
    let level = Market::from_closes(coin("ETH"), (0..270).map(|day| (day * DAY, 100 * SCALE)));
    let new = Market::from_closes(coin("SOL"), (255..270).map(|day| (day * DAY, 100 * SCALE)));
    let found = count(&both, &[fallen(), level])?.unwrap();
    assert_eq!((found.days, found.together), (70, 10));
    assert_eq!(found.each, [("above_average", 70), ("dip", 30)]);
    assert_eq!(count(&both, &[fallen(), new])?, count(&both, &[fallen()])?);

    let short = Market::from_closes(coin("XBT"), (0..259).map(|day| (day * DAY, 100 * SCALE)));
    assert!(count(&both, &[short])?.is_none());
    Ok(())
}

#[laravel::test]
async fn days_without_fear_and_greed_are_left_out(_app: Application) -> laravel::Result<()> {
    let fearful = Rules {
        greed: Some(50),
        ..simple()
    };
    let market = [Market::from_closes(
        coin("XBT"),
        (0..500).map(|day| (day * DAY, 100 * SCALE)),
    )];
    // Readings start on day 300 and miss a few, then stop on day 400 for a month.
    let moods: HashMap<i64, i64> = (300..500)
        .filter(|day| ![320, 321, 322].contains(day) && !(400..430).contains(day))
        .map(|day| (day * DAY, 20))
        .collect();
    let result = past::run(&fearful, &market, &moods, START, None, FEE)?.unwrap();
    assert_eq!((result.from, result.to), (300 * DAY, 407 * DAY));
    assert_eq!(result.still_open, 1);
    assert!(past::run(&fearful, &market, &HashMap::new(), START, None, FEE)?.is_none());
    Ok(())
}

// Made-up markets.

struct Dice(u64);

impl Dice {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mixed = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((mixed ^ (mixed >> 31)) >> 11) as f64 / (1_u64 << 53) as f64
    }

    /// Near enough normal.
    fn normal(&mut self) -> f64 {
        (0..12).map(|_| self.next()).sum::<f64>() - 6.0
    }
}

/// Hourly prices that move about 3% a day. `drift` gives the push on each day, in percent.
fn market(code: &str, seed: u64, days: i64, mut drift: impl FnMut(i64) -> f64) -> Market {
    let mut dice = Dice(seed);
    let mut price = 1_000.0_f64;
    let mut market = Market::from_closes(coin(code), []);
    let scaled = |price: f64| (price * SCALE as f64) as i64;
    for day in 0..days {
        let push = drift(day) / 2_400.0;
        let first = market.hourly.len();
        for hour in 0..24 {
            let path: Vec<f64> = (0..4)
                .map(|_| {
                    price *= (push / 4.0 + 0.003 * dice.normal()).exp();
                    price
                })
                .collect();
            let open = market.hourly.last().map_or(scaled(1_000.0), |last| last.close);
            let edge = |pick: fn(f64, f64) -> f64| scaled(path.iter().copied().reduce(pick).unwrap());
            market.hourly.push(Candle {
                start: EPOCH + day * DAY + hour * HOUR,
                open,
                high: open.max(edge(f64::max)),
                low: open.min(edge(f64::min)),
                close: scaled(price),
            });
        }
        let hours = &market.hourly[first..];
        market.daily.push(Candle {
            start: EPOCH + day * DAY,
            open: hours[0].open,
            high: hours.iter().map(|hour| hour.high).max().unwrap(),
            low: hours.iter().map(|hour| hour.low).min().unwrap(),
            close: hours[23].close,
        });
    }
    market
}

/// Without the hours, which is quicker.
fn daily(market: Market) -> Market {
    Market {
        hourly: Vec::new(),
        ..market
    }
}

/// Buys into a climb, and takes a gain or a loss without waiting for it to end.
fn climber() -> Rules {
    Rules {
        average_days: 20,
        above_average: Some(2),
        take_profit: Some(15),
        stop_loss: 8,
        ..simple()
    }
}

/// Follows the price up, with stops wide enough to stay in.
fn follower() -> Rules {
    Rules {
        average_days: 20,
        above_average: Some(2),
        below_average: Some(2),
        take_profit: None,
        stop_loss: 15,
        ..simple()
    }
}

/// Long climbs and shorter falls, of uneven lengths.
fn waves(day: i64) -> f64 {
    if day % 73 < 45 { 1.1 } else { -1.5 }
}

fn judged(rules: &Rules, markets: &[Market], tries: i64) -> laravel::Result<Verdict> {
    Ok(judge(rules, markets, &HashMap::new(), START, None, FEE, tries)?.unwrap())
}

#[laravel::test]
async fn a_real_trend_can_hold_up(_app: Application) -> laravel::Result<()> {
    let prices = [daily(market("XBT", 1, 2_000, waves))];
    let verdict = judged(&climber(), &prices, 1)?;
    assert_eq!(verdict.answer, Answer::HeldUp, "{verdict:#?}");
    assert_eq!(verdict.summary, "This held up in our checks. It may still lose money.");
    let (low, high) = verdict.likely.unwrap();
    assert!(low < high && low > 0);
    // The same settings always get the same answers, but trying many versions raises the bar for all of them.
    let checks = verdict.checks.unwrap();
    let after_many = judged(&climber(), &prices, 1_000_000)?;
    assert_eq!(after_many.likely, verdict.likely);
    let checks_after = after_many.checks.unwrap();
    assert_eq!(checks_after.better_than_random, checks.better_than_random);
    assert!(checks_after.sure < checks.sure);
    let words = format!("{} {}", verdict.summary, verdict.reasons.join(" ")).to_lowercase();
    for word in ["proven", "passed", "approved", "score"] {
        assert!(!words.contains(word), "{words}");
    }
    Ok(())
}

#[laravel::test]
async fn few_trades_are_never_enough_unless_it_ran_out_of_money(_app: Application) -> laravel::Result<()> {
    let falling = [market("XBT", 3, 900, |_| -0.1)];
    let slow = Rules {
        stop_loss: 40,
        take_profit: Some(60),
        wait_hours: 168,
        ..simple()
    };
    let verdict = judged(&slow, &falling, 1)?;
    assert!(verdict.past.trades < 30 && verdict.past.made < 0, "{verdict:#?}");
    assert_eq!(verdict.answer, Answer::NotEnoughEvidence);
    assert!(verdict.checks.is_none() && verdict.likely.is_none());

    let broke = Rules {
        max_loss: 3,
        stop_loss: 5,
        ..simple()
    };
    let verdict = judged(&broke, &falling, 1)?;
    assert!(verdict.past.trades < 30 && verdict.past.stopped.is_some());
    assert_eq!(verdict.answer, Answer::LostMoney);

    let short = [market("XBT", 3, 60, |_| 0.0)];
    assert!(judge(&simple(), &short, &HashMap::new(), START, None, FEE, 1)?.is_none());
    Ok(())
}

/// Quick to trade, so there is always enough to judge.
fn styles() -> [Rules; 4] {
    [
        follower(),
        Rules {
            trail: Some(8),
            ..follower()
        },
        Rules {
            above_average: None,
            dip: Some(8),
            take_profit: Some(8),
            stop_loss: 8,
            ..simple()
        },
        Rules {
            above_average: None,
            stop_loss: 6,
            take_profit: Some(12),
            calm: Some(10),
            ..simple()
        },
    ]
}

#[laravel::test]
async fn luck_alone_does_not_hold_up(_app: Application) -> laravel::Result<()> {
    for (rules, seed) in styles().iter().zip(100..) {
        let verdict = judged(rules, &[daily(market("XBT", seed, 1_500, |_| 0.0))], 1)?;
        assert_ne!(verdict.answer, Answer::HeldUp, "{rules:?} {verdict:#?}");
    }
    Ok(())
}

/// How often luck alone holds up, and how long an answer takes. Slow, so only when asked:
/// `cargo test --release --test verdict measure -- --ignored --nocapture`
#[laravel::test]
#[ignore = "a measurement, not a check"]
async fn measure_false_answers_and_speed(_app: Application) -> laravel::Result<()> {
    speed()?;
    for (name, drift) in [("no trend", 0.0), ("a steady climb of 0.1% a day", 0.1)] {
        let mut counts: HashMap<Answer, usize> = HashMap::new();
        let mut one_reason: HashMap<String, usize> = HashMap::new();
        for seed in 0..250 {
            let made_up = [market("XBT", 1_000 + seed, 2_900, |_| drift)];
            for rules in styles() {
                let verdict = judged(&rules, &made_up, 1)?;
                *counts.entry(verdict.answer).or_default() += 1;
                if verdict.answer == Answer::HeldUp {
                    *one_reason
                        .entry(format!("trail {:?} dip {:?}", rules.trail, rules.dip))
                        .or_default() += 1;
                }
            }
        }
        println!("{name}: {counts:?} {one_reason:?}");
    }
    Ok(())
}

fn speed() -> laravel::Result<()> {
    let ten_years = ["XBT", "ETH", "SOL", "XRP", "ADA"].map(|code| market(code, code.len() as u64 + 7, 3_650, waves));
    for coins in [1, 5] {
        let started = std::time::Instant::now();
        run(&follower(), &ten_years[..coins]);
        let replay = started.elapsed();
        let started = std::time::Instant::now();
        past::chances(&follower(), &ten_years[..coins], &HashMap::new(), FEE)?;
        println!("{coins} coins: days it could have bought {:?}", started.elapsed());
        let started = std::time::Instant::now();
        let verdict = judged(&follower(), &ten_years[..coins], 1)?;
        println!(
            "{coins} coins, ten years by the hour: replay {replay:?}, whole answer {:?} ({:?}, {} trades)",
            started.elapsed(),
            verdict.answer,
            verdict.past.trades
        );
    }
    Ok(())
}
