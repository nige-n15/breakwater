# Buy-the-dip rule: failed

Tested 23 December 2026 on hourly Kraken BTC/USD prices. The rule and pass marks were fixed before the first result.

**Rule and pass marks**, from the test script:

```text
Dip rule, fixed before any result was seen.
Checks at 08,12,16,20 UTC. When flat: bid 5% below the last close, moved at each check. Size 29% of the fund (about 95 of 331 dollars).
A bid fills when a later hour trades below it. Stop 7% below entry, live at once. At +10% sell half, then trail the rest 5% below the high.
Fees: 0.40% on resting orders, 0.80% plus 0.05% slippage on stops. If one hour touches stop and target, assume the stop.
Fund floor: 22% below the start sells everything and ends the run.
PASS needs all of: profit after fees in 2017-22 AND in 2023-24; worst drop under 22%; at least 30 trades in each;
and beating a plain hold of the same average share in Bitcoin, in both periods.
```

| Period | Return | Worst drop from peak | Trades | Bitcoin |
| --- | --- | --- | --- | --- |
| 2017-22 | -22.0%, floor hit November 2018 | 32.6% | 108 | +1606% |
| 2023-24 | +15.6% | 5.9% | 17 | +465% |

It failed on profit in 2017-22, worst drop, number of trades in 2023-24, and beating a hold of the same average share. All seven nearby settings also lost money in 2017-22.

**One-year runs with a 22% floor**, starting each week from 2017 to 2022:

| Rule | Lost money | Hit the floor | Middle result | Worst |
| --- | --- | --- | --- | --- |
| Buy the dip, 29% | 60% | 7% | -5.2% | -23.0% |
| 50-day average, 25% | 28% | 0% | +24.7% | -21.4% |
| 50-day average, 55% | 28% | 18% | +45.8% | -26.8% |

The 50-day rule was chosen using 2017-22, so its figures flatter it. These years also contain a very large rise in Bitcoin. Prices from 2025 on have not been used by either test.
