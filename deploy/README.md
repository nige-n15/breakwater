# Hosting on Coolify

One container runs everything: the site, the database file and the five-minute timer. There is no nginx, PHP, separate database or scheduler to set up. Practice trading works straight away. Real trading stays off until you set it up yourself in the terminal.

1. Add the repository as an application with the **Dockerfile** build pack. Port **8080**, health check **/up**.
2. Mount a persistent volume at `/app/storage`. **It holds the database. Without it, every deploy erases the pots and the accounts.**
3. Keep it to **one** replica. The database is a single file.
4. Set these in Coolify, never in Git:

   | Variable | Value |
   | --- | --- |
   | `APP_KEY` | Output of `cargo run -- key:generate --show`, run on your own computer |
   | `APP_URL` | The public `https://` address |
   | `PILOT_CAPITAL` | Pounds in each new practice pot. Default `200` |
   | `PILOT_POTS` | `size:drop limit` in percent. Default `25:35,55:50` |
   | `PILOT_FEE_BPS` | Kraken's fee in hundredths of a percent. Default `80` |
   | `ANTHROPIC_API_KEY` | Turns on the **Ask** button. Add it as a secret |

   Changing the pot settings never alters pots that already exist.
5. Deploy. Database changes are applied on every start. The first build compiles the framework, so it is the slow one.
6. Add people in the Coolify terminal. This is the only way to create accounts. New people are read-only unless you say otherwise.

   ```sh
   breakwater user:add you@example.com --full-access
   breakwater user:add friend@example.com
   ```

7. Sign in and choose **Start the practice run**.

| Command | What it does |
| --- | --- |
| `breakwater pilot:start` / `pilot:pause` | Allow or pause buying |
| `breakwater pilot:unlock 55` | Let the 55% pot buy again after its drop limit |
| `breakwater fund:restart` | Let the fund buy again after its floor. The floor then counts from the lower value |
| `breakwater user:add someone@example.com` | Also resets that person's password and signs them out |

## Load past prices

Kraken's public API only goes back two years for days and 30 days for hours. To keep all of its history for Bitcoin, Ethereum, Solana and XRP, in pounds, dollars and euros, run this once in the Coolify terminal:

```sh
breakwater prices:import
```

It downloads about 30 MB from the archives on [Kraken's support page](https://support.kraken.com/articles/360047124832-downloadable-historical-ohlcvt-open-high-low-close-volume-trades-data) and adds about 50 MB to the database. It is safe to run while the site is trading, and to run again if it stops partway. The site then adds new prices once a day.

- Kraken publishes each quarter a few weeks after it ends. Until then, hours between the last archive and 30 days before your first import are missing. Run it again when the next quarter is out to fill them.
- `--coins=ADA,DOGE` loads other coins.
- `--folder=/path` reads files you have already unzipped, such as `XBTGBP_1440.csv`.

The prices are for your own use. Don't publish them or put them in Git.

## Show your Kraken account

1. In Kraken, make a **new** API key with only these permissions: Query funds, Query open orders & trades, and Query closed orders & trades. It can look but can't trade or move money. Limit it to this server's IP address.
2. Add `KRAKEN_KEY` and `KRAKEN_SECRET` in Coolify as secrets and redeploy. Never send them to anyone or put them in Git.

The account appears within a minute or two, for everyone who can sign in. Breakwater refuses a key that can deposit, withdraw or use Earn. When someone asks the assistant about the account, its figures are sent to Anthropic. For real trading, replace this key with the one described under [Real money](#real-money).

## The Ask button

1. In the [Claude Console](https://platform.claude.com), make an API key just for this website and set a monthly spending limit. This is billed separately from a claude.ai plan.
2. Add it in Coolify as `ANTHROPIC_API_KEY` and redeploy. Never send it to anyone or put it in Git.

The same key pays for the comments beside the chart. Each one costs a few cents, about every ten minutes, and only while someone has the page open and on screen. Pause them on the page to spend nothing.

Questions, and the figures needed to answer them, are sent to Anthropic. The model it uses needs Anthropic's standard 30-day data retention. Chats are deleted from this server after 90 days without use.

### Stop-losses and take-profits

People with full access can ask for these on coins already in the Kraken account. They are real orders.

1. The account needs the trading key from step 2 of [Real money](#real-money), not the one that can only look. `LIVE_MAX_GBP` doesn't matter here, because these only sell.
2. Each person sets up two-step sign-in, under Settings. If they typed their last code more than 12 hours ago, they sign out and in again first.
3. Start with one very small order, and check it on Kraken.

To change or cancel one, use Kraken.

## Automatic trading

This trades real money by itself, inside limits you choose. It has not been tested on past prices, so start very small and only with money you can lose.

1. Follow steps 1, 2 and 4 of [Real money](#real-money). For the first weeks, set `LIVE_MAX_GBP` lower, such as `50`: it is the most that can be in its open trades at once.
2. Sign in and set up two-step sign-in, under Settings.
3. Open Settings, then Trading. Set your limits, and look at "Next check-in" to see what it would do.
4. Press **Switch it on** and type a code.

- Only one of this and the 50-day rule can use real money at a time.
- It pays with the free cash in the currency you choose. It never sells coins you bought yourself.
- Each coin it buys gets a stop-loss that waits on Kraken, so it still sells if this server is down. Leave those orders alone. Every other reason to sell is checked here every five minutes.
- If it halts, look at your orders on Kraken, then press **I've checked** and switch it on again.
- With "The assistant can hold back a buy" on, each possible buy is sent to Anthropic first. If it can't be reached, nothing is bought.

## Real money

Real trading uses one fund, separate from the practice pots. It buys and sells BTC/GBP with the 50-day rule, puts at most 25% of the fund into Bitcoin at each buy, and sells everything if the fund loses 22%. You can change these under **Change settings** on the page. Practice mode is optional. Read `docs/research/fifty-day-rule.md` first: the rule passed its test, but it lost money in a third of the one-year runs.

1. Stop any other bot that uses the same Kraken account. Two bots can spend each other's money.
2. In Kraken, make a **new** API key with only these permissions: Query funds, Query open orders & trades, Query closed orders & trades, and Create & modify orders. Leave Deposit, Withdraw and Earn off. Set no expiry date. Limit it to this server's IP address. Breakwater refuses any other kind of key.
3. Have at least `LIVE_MAX_GBP` **pounds** free in Kraken. Dollars do not count, and neither do pounds tied up in open orders.
4. Add these in Coolify yourself, as secrets, and redeploy. Never send them to anyone or put them in Git.

   | Variable | Value |
   | --- | --- |
   | `LIVE_MAX_GBP` | The most real money, in whole pounds. Start with `200`. No screen can raise it |
   | `KRAKEN_KEY` | The API key |
   | `KRAKEN_SECRET` | The private key |

5. In the Coolify terminal, run `breakwater live:check`. It tests the key and asks Kraken to check an order without placing it.
6. Run `breakwater live:start`.

| Command | What it does |
| --- | --- |
| `breakwater live:pause` | Stop buying. It still sells when the rule says so |
| `breakwater live:stop` | Sell everything and stay out. The website has the same button |
| `breakwater live:clear` | Allow trading after it halted itself. Check your orders on Kraken first |
| `breakwater live:record-sale 49.25` | Record that you sold the fund's Bitcoin yourself, and the pounds you got after fees |
| `breakwater live:start` | Also resumes after a pause or a stop. After a stop, the floor counts from what is left |

- Checks run every five minutes, and there is no stop-loss order at Kraken. If this server is down, nothing is sold. Sell by hand in Kraken if you need to, then run `live:record-sale` **as soon as the server is back**. If it notices Bitcoin has gone, it halts and asks you first.
- Do not put your own sell orders on Bitcoin the fund needs. They tie it up, and the fund's sale is refused.
- A fast fall can sell below the floor.
- It halts instead of guessing when Kraken's records and its own do not match.
- Lowering `LIVE_MAX_GBP` shrinks the next buy. Removing it stops buying but not selling. Raising it does not add money to a fund that already exists.
