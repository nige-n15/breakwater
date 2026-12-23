"""Final test of the 50-day rule at 25%. Committed before it was run. Run it once.

Rule: hold Bitcoin while the last completed UTC close is above its 50-day average, else cash.
Buys put 25% of the fund in at the next day's open. Every trade costs 0.85% (0.80% fee, 0.05% slippage).
A 22% loss from the start sells everything and ends the run, checked at each hour's low.
Period: 1 January 2023 to 22 December 2026, BTC/USD on Kraken. The rule was chosen on 2017-22.

PASS needs all of:
  1. Profit after costs over the whole period.
  2. Beats holding the same average share of Bitcoin all the time (rebalanced daily, free).
  3. No one-year run, starting each week, hits the 22% floor.
  4. At most 40% of those one-year runs lose money.

Usage: python3 fifty_day.py ohlc.csv   (pair, open time, open, high, low, close; prices x 10^8)
"""
import csv, datetime as dt, sys

DAY, COST, SIZE, FLOOR = 86400, 0.0085, 0.25, 0.22
utc = lambda *a: int(dt.datetime(*a, tzinfo=dt.timezone.utc).timestamp()) // DAY
days = {}
for row in csv.reader(open(sys.argv[1])):
    if "XBT" not in row[0] and "BTC" not in row[0]:
        continue
    o, h, l, c = (int(x) / 1e8 for x in row[2:6])
    d = days.setdefault(int(row[1]) // DAY, [o, l, c])
    d[1], d[2] = min(d[1], l), c


def run(first, last):
    missing = [d for d in range(first - 50, last + 1) if d not in days]
    assert not missing, f"missing days {missing[:3]}"
    cash, units, trades, peak, drop, shares = 1.0, 0.0, 0, 1.0, 0.0, []
    for d in range(first, last + 1):
        closes = [days[i][2] for i in range(d - 50, d)]
        o, low, close = days[d]
        up = closes[-1] * 50 > sum(closes)
        if up and not units:
            spend = cash * SIZE
            cash, units, trades = cash - spend, spend / (o * (1 + COST)), trades + 1
        elif not up and units:
            cash, units, trades = cash + units * o * (1 - COST), 0.0, trades + 1
        if units and cash + units * low <= 1 - FLOOR:
            return dict(ret=cash + units * low * (1 - COST) - 1, floor=True)
        value = cash + units * close
        peak = max(peak, value)
        drop = max(drop, 1 - value / peak)
        shares.append(units * close / value)
    share, hold = sum(shares) / len(shares), 1.0
    for d in range(first, last + 1):
        hold *= 1 + share * (days[d][2] / days[d][0] - 1)
    return dict(ret=value - 1, floor=False, trades=trades, drop=drop, share=share, hold=hold - 1)


if __name__ == "__main__":
    first, last = utc(2023, 1, 1), utc(2026, 12, 22)
    whole = run(first, last)
    years = [run(s, s + 364) for s in range(first, last - 363, 7)]
    print("whole period", whole, "BTC", round(days[last][2] / days[first][0] - 1, 3))
    for y in (2023, 2024, 2025, 2026):
        print(y, run(utc(y, 1, 1), min(last, utc(y + 1, 1, 1) - 1)))
    rets = sorted(y["ret"] for y in years)
    lost, hits = sum(r < 0 for r in rets) / len(rets), sum(y["floor"] for y in years)
    print(f"one-year runs {len(rets)}  lost {lost:.0%}  floor hits {hits}  middle {rets[len(rets)//2]:+.1%}  worst {rets[0]:+.1%}")
    marks = [whole["ret"] > 0, not whole["floor"] and whole["ret"] > whole["hold"], hits == 0, lost <= 0.40]
    print("marks", marks, "PASS" if all(marks) else "FAIL")
