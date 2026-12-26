# Roadmap: from two practice pots to a bot platform

The aim is a platform where you set up as many trading bots as you like, and someone like Wayne, 68, can see at a glance what they are doing. It is hosted on one Coolify server.

The next big piece of work is [seeing and changing your Kraken trades](kraken-account.md). The page it happens on is [the trading desk](trading-desk.md).

## What already fits

- Each pot is a database row with its own size, drop limit, money and history. Pots do not affect each other.
- `trading/account.rs` applies every limit in one place and does not know which rule asked for the trade.
- `trading/kraken.rs` is the only code that talks to an exchange.
- Accounts are either read-only or full access.

## Steps, in order

Build each step when the one before it is in use. Each is small enough for one pull request.

1. **Bots instead of pots.** Rename `pots` to `bots`. Add `name`, `rule`, `settings` (JSON), `decides_on` and `trades_on`. The two pots become the first two bots. `PILOT_POTS` goes away.
2. **A screen to set up a bot.** Full-access people can create, pause and retire bots. Money rules are fixed at creation, so results stay comparable. A changed rule is a new bot.
3. **More rules.** The average's length is now a setting. Turn `rising()` into a `Rule` enum with its own typed settings. Every rule gets the same completed prices and answers one question: hold or not?
4. **Backtest before start.** Run a new bot over past prices with the same `Account::step` that trades it. Show return, worst drop and number of trades beside simply holding Bitcoin. Keep the newest data untouched until a rule is final.
5. **More markets.** Read tick size and precision from Kraken for each pair instead of assuming BTC/GBP's.
6. **Alerts.** Email when a bot trades, reaches its drop limit or stops updating.
7. **Real money.** Built early, for one fund using the 50-day rule at 25%. See `src/trading/live.rs`. More real bots come after the steps above.
8. **Ask.** Built. The assistant explains, analyses, and trades a separate practice account after a person presses Yes. It can sell the fund's Bitcoin and stop, and place a [stop-loss or take-profit](kraken-account.md#built-stop-losses-and-take-profits) on coins you hold. Buying with real money from the chat waits for the rest of [step 3](kraken-account.md).
9. **Automatic trading.** Built. It opens and closes real trades by itself, inside the limits on the Trading settings page. See [how it works](kraken-account.md#automatic-trading).
10. **Help choosing the settings.** The first step is built: the assistant tries settings on past prices and suggests some, and a person saves them. Next is a connector, so people can do this from their own Claude or ChatGPT. See [the plan](settings-help.md).
11. **Strategies, then several bots.** Four steps:
    1. Built. Named strategies. A bot follows its strategy: safer changes at once, riskier ones with a code and a day later.
    2. Built. Practice bots, each tried on [past prices](https://support.kraken.com/articles/360047124832-downloadable-historical-ohlcvt-open-high-low-close-volume-trades-data) first, with the assistant checking its protection.
    3. Half built. Stop-losses and take-profits that wait on Kraken, so they work when this server is down. Built for coins a person holds. Next, for the coins the real-money bot buys: placed right after each buy, and cancelled before the bot sells for any other reason. Don't attach them to the buy with `close[...]`, which Kraken drops on 1 February 2027.
    4. Several live bots. Each has its own coins and amounts, and no two share a coin. A changed strategy reaches every bot that uses it, by the same rule. Limits for the whole account sit above them all, including a total loss limit. Orders still go one at a time, an unclear one halts every bot, and one button stops everything.

Move to PostgreSQL if there is ever more than one replica, or if many bots start to wait for the database.

## Gates for real money

- Pass marks are written down **before** testing the rule on prices it has not seen, and it passes. The 50-day rule did. **Automatic trading has not been tested this way.** Trying settings on past prices doesn't count, because nothing is kept back. The owner chose to start it with very small amounts instead, on their own account. Test it before it uses more, or anyone else's money.
- Two-factor sign-in works. Built. The website can only start automatic trading, or let it take more risk, with a code. It can stop the fund but never start or raise it.
- `LIVE_MAX_GBP` (first value `200`) is a hard ceiling on all real money in all bots. It is checked in the one function that can place an order. If it is missing, nothing trades. No screen can raise it.
- Orders are tested against a pretend Kraken first, including timeouts. An order with an unknown result is looked up, never sent again blindly.
- There is an emergency stop, and real and practice bots cannot be mistaken for each other.
- The Kraken key cannot withdraw money, is locked to the server's address and exists only in Coolify.
