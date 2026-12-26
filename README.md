# Breakwater

A calm way to keep an eye on Bitcoin trading, built on the [Laravel Rust](https://laravel.com/rust) beta. It trades practice money. One small real-money fund is built in, but it stays off until you set it up on the server (see `deploy/README.md`).

Two pots start with £200 each. Once a day, each asks one question: did Bitcoin finish yesterday above its average price for the last 50 days?

- **Yes:** hold Bitcoin, using 25% of one pot and 55% of the other.
- **No:** sit in cash.

BTC/USD prices decide because that market is busiest. Trades are simulated at live BTC/GBP prices with Kraken's fee and a little slippage. A pot that falls too far from its peak stops buying until someone unlocks it.

## Your Kraken account

Add a Kraken API key and the home page shows the whole account: what it is worth in pounds, each coin, orders waiting and the latest trades. It updates every minute. A key that can only look is enough. See [deploy/README.md](deploy/README.md#show-your-kraken-account).

## The trading desk

The home page shows live candles from Kraken, the markets you choose, and your waiting orders and trades drawn on the chart. Pick pounds, dollars or euros, one at a time.

Beside the chart, the assistant comments about every ten minutes and sometimes suggests an order to add, move or cancel. The server checks each idea against the real account first. Nothing here can place an order. It only runs while someone has the page open, and full-access people can pause it.

Breakwater is independent of Kraken. The charts use TradingView's [Lightweight Charts](https://www.tradingview.com/), and the mood figure comes from [alternative.me](https://alternative.me/crypto/fear-and-greed-index/).

## Ask

Everyone who signs in has an **Ask a question** button. It answers questions about the money, the trades and Bitcoin's price, using Claude. People with full access can also ask it to:

- buy or sell Bitcoin in the practice account, which everyone shares and the daily rule never touches
- sell all the real-money fund's Bitcoin and stop real trading
- place a stop-loss, a take-profit or both on coins already in the Kraken account, with real money. This needs two-step sign-in

Nothing is traded until they press **Yes**. It can't buy with real money.

## Run it locally

You need Rust 1.99+, Node 24 and the [Laravel CLI](https://laravel.com/rust/docs/installation).

```sh
cp .env.example .env && npm install
laravel key:generate && laravel migrate
laravel user:add you@example.com --full-access
laravel dev
```

## Where things are

| File | Job |
| --- | --- |
| `src/trading/account.rs` | The rule, order sizes, fees and limits |
| `src/trading/kraken.rs` | Reads public prices from Kraken |
| `src/trading/pilot.rs` | Runs every five minutes, decides once a day |
| `src/trading/exits.rs` | Stop-losses and take-profits asked for in the chat |
| `src/ai/assistant.rs` | What the assistant is told and what it can do |
| `src/ai/watcher.rs`, `src/ai/ideas.rs` | The regular comments, and the checks on each idea |
| `src/trading/markets.rs` | Quotes, candles and market trades for the desk |
| `src/http/handlers/home.rs`, `resources/js/pages/Home.tsx` | The page people see |
| `src/two_factor.rs` | Sign-in codes from a phone, and recovery codes |
| `CHANGELOG.md` | What has changed, shown on the "What's new" page |
| `src/console/mod.rs` | Commands, including adding people |

Check changes with `cargo test`, `cargo clippy --all-targets`, `npm test` and `npm run check`.

Hosting: [`deploy/README.md`](deploy/README.md). What comes next: [`docs/roadmap.md`](docs/roadmap.md).
