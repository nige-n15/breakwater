# Spec: see and change your Kraken trades

Status: **steps 1 and 2, [automatic trading](#automatic-trading), and [stop-losses and take-profits](#built-stop-losses-and-take-profits) from step 3 are built.** The rest of step 3, and step 4, are not.

Breakwater becomes a simple way to look after one Kraken account, with an assistant that can explain it and prepare trades. The 50-day rule becomes an optional extra.

Each person uses their own copy of Breakwater with their own Kraken account. Money from different people is never mixed in one account.

## What it must do

1. Show the real account: balances, open orders, recent trades and total value in pounds.
2. Let the assistant answer questions about all of it.
3. Let a person buy, sell, cancel an order or change its price by asking the assistant. There is no order form.
4. Explain the risks of a trade before the person agrees to it.

## Rules that never bend

- Nothing real is sent to Kraken until a person presses **Yes** on a card written by the server, not by the assistant. Automatic trading is the exception: a person agrees to its limits instead.
- Placing or changing a real trade needs two-factor sign-in. The fund's existing stop button does not.
- No borrowing, no withdrawals, no deposits. The key must not be able to do any of them.
- Every order and change is saved before it is sent, and never sent twice. If the result is unclear, look it up.
- Money and coin amounts are whole numbers scaled by 10^8, never floats.
- View-only people can see everything and ask questions, but change nothing.
- After every real order, the server shows a strong warning to check it on Kraken itself. It is never left to the assistant.

## Step 1: see the account

**Page.** The Kraken account goes at the top of Home:

- total value in pounds, and when it was last checked
- each asset: amount, value, and how much is tied up in orders
- open orders of every type, in plain words: "Sell 0.002 Bitcoin if the price reaches £45,000"
- the last 20 trades, with price and fee

The rule and the practice pots move below it, and only show if they have been started.

**Data.** New read functions in `broker.rs`:

| Kraken call | Used for | Key permission |
| --- | --- | --- |
| `BalanceEx` | Balances. Free to use = `balance + credit - credit_used - hold_trade` | Query funds |
| `OpenOrders` | Open orders | Query open orders & trades |
| `TradesHistory` | Trades, up to 100 a page, using `cursor` | Query closed orders & trades |
| `QueryOrders` | What was behind each trade, up to 50 orders at a time, once each | Query closed orders & trades |

A view-only key with these three permissions is enough. `check_key` stays strict for trading, so viewing gets its own check: it refuses a key that can withdraw, deposit or use Earn.

**Details to get right**

- **Rate limit.** Kraken's lowest tier allows a count of 15, falling by 0.33 a second. One full refresh costs 4, or 5 when there are new trades to explain. Keep each refresh for 30 seconds and share it between everyone, the page and the assistant.
- **Nonces.** Kraken refuses a request whose nonce is lower than the last. Two calls at once can arrive out of order, so private calls must go one at a time.
- **Any asset.** `balance()` only knows pounds and Bitcoin today. Read all of them. Kraken adds endings such as `.F`, `.B`, `.S` and `.M` for coins earning rewards: group them with the main coin and say which part can't be traded directly.
- **Values.** Use the pound price, or the dollar price converted if there is none. If neither exists, show the amount and "No price". Never count it as zero without saying so.
- **Profit and loss.** Go back through the trades to when none of the coin was held, and count from there, so an old gap doesn't matter. Coins sent in from elsewhere have no known cost, so leave it out instead of guessing. If some were sent away, the oldest are taken to have gone first.
- **Failures.** If Kraken can't be reached, show the last good figures with their time and a clear warning.

**Assistant.** `look_at_accounts` and `look_at_orders` also return the Kraken account. Holdings and trades are then sent to Anthropic when someone asks a question, so the note in the Ask panel must say so.

**Done when** a pretend Kraken with several coins, rewards balances, open orders and an outage shows correctly on the page and to the assistant, and a view-only key works while a key that can withdraw is refused.

## Step 2: two-factor sign-in

Built, in `src/two_factor.rs`. The page calls it "Two-step sign-in", under Settings.

- Six-digit codes from any authenticator app (TOTP, RFC 6238). The framework has nothing built in, so this is ours.
- Set up from the page by scanning a QR code, then typing one code and the password. That also signs out every other device.
- Ten recovery codes, shown once and stored hashed. The app secret is stored encrypted with `APP_KEY`, so keep the old key in `APP_PREVIOUS_KEYS` if it ever changes.
- Asked for at every sign-in once it is on. "Keep me signed in" still works on a device that has passed it.
- Each code works once. Five wrong codes lock it for 15 minutes.
- Turning it off, or getting new recovery codes, needs a code.
- `breakwater user:reset-two-factor <email>` in the terminal, for when the phone and the recovery codes are both lost.

**For real trades from the chat:**

- A real trade needs a code from the last 12 hours, because "Keep me signed in" can last much longer. No route or tool may reach a real trade without it. The browser keeps the time a code was last typed on that device, encrypted. When it is too old, the assistant says to sign out and in again, so there is nowhere new to type a code.
- The assistant never asks for a password, a code or a key, and tells the person not to type one into the chat.

## Automatic trading

Built, in `src/trading/trader.rs`. Every five minutes it looks at the coins a person chose and may open or close a trade with real money, without asking. The page is Settings, then Trading.

**The settings decide.** `plan.rs` turns the settings, the prices and the account into one decision for each coin. The page's "Next check-in" uses the same function, so it can't say one thing and do another. Claude looks at each buy before it is sent and may hold it back for four hours. It can't start a trade, change its size or stop a sale.

| To buy | To sell |
| --- | --- |
| Every signal that is on must agree, or as many as the person asked for: above its average, a normal day, not too much greed, a dip | The stop-loss always sells alone. Any one of the others is enough, unless the person asked for two or three together: below its average, a fall from its best price, a big enough gain |
| Every limit must have room: each buy, each day, each coin, all coins, the bot's loss, what all the bots may lose together, `LIVE_MAX_GBP` | No limit ever stops a sale |

**Several live bots.** Up to six, each with its own strategy, coins, amounts and switch. The first is always there, and the others are added on the Trading page, which shows what each one holds, what waits on Kraken for it, and what it has done. Its settings are on its own page.

- No two can trade the same coin, so there is never a question of whose coins are whose.
- They are checked together, in turn. Every sale comes before any buy, and there is one buy at each check between them all.
- `LIVE_MAX_GBP` is shared. So is a limit on what they may lose together, which starts as the first bot's own. A lower one starts at once, and a higher one needs a code and a day. It counts bots that have been deleted.
- If one bot's prices can't be read, the others still sell, but nothing is bought.
- An order that isn't clear halts all of them, because they share one account.
- Bots that follow the same strategy change together, with one code, whether it is changed on a bot's page or the Strategies page. Cancelling a waiting change for one of them leaves the others alone, and that one stops following the strategy.

**What keeps it safe**

- It is off until someone switches it on with a two-factor code. That first asks Kraken to check an order without placing it.
- A setting that takes more risk starts 24 hours later. It needs a code typed on that device in the last 24 hours, unless the bot is off and holds nothing. Until it starts, the front page says so and offers to cancel it. Safer settings start at once, and stopping never needs a code.
- It sells only what it bought. If coins leave the account, it counts its own as gone first.
- One open trade for each coin, and one buy at each check, however many bots there are. It sells before it buys.
- After losing the chosen amount it stops buying until someone starts it again.
- **A stop-loss waits on Kraken** for each coin it buys, in `src/trading/guards.rs`. With a take-profit in the settings they go as a pair, and only one can sell. It is placed as an order of its own straight after the buy. Kraken can attach one to the buy itself, but drops that on 1 February 2027.
- When the trailing stop rises, the one on Kraken is moved up in steps of at least 0.2%.
- To sell for any other reason it first cancels the one on Kraken, then asks Kraken whether that sold anything. It sells only when Kraken says the order is gone and sold nothing. Otherwise the sale could take the owner's coins.
- If a person cancels one on Kraken, it isn't put back for that trade, and the page says so.
- If an order's result isn't known, it looks it up. If Kraken still has no answer, it halts until a person has checked.
- After each trade, the front page asks for it to be checked on Kraken.

**What it can't do**

- Promise a gain. The page can [try settings on past prices](settings-help.md), but only roughly, and that proves little.
- Move with the average or look at buys while this server is down. Its stop-loss and take-profit do work then, because they wait on Kraken.

## Step 3: change trades

Only the stop-loss and take-profit row below is built. It uses the chat's approval step, not proposals.

**What you can do**

| Action | Kraken call | Notes |
| --- | --- | --- |
| Buy or sell now | `AddOrder`, limit, `IOC` | Trades at once up to the worst price on the card. Anything left is cancelled |
| Buy or sell at a price | `AddOrder`, limit, `GTC` | Waits until filled or cancelled |
| Add a stop-loss or take-profit | `AddOrder`, `stop-loss` or `take-profit`, or `AddGroup` for both | **Built.** Sales only. It sits at Kraken, so it works even when this server is down |
| Change an order's price or size | `AmendOrder` | Keeps the same order number. Check Kraken's rules for stop-losses first; where it can't amend one, never leave a gap without protection unseen |
| Cancel an order | `CancelOrder` | Any open order, including ones made on Kraken |

All of these work with the *Create & modify orders* permission. Any market priced in the currency chosen on the page is allowed: pounds, dollars or euros. The limits below stay in pounds, converted at the price now. Read each one's price step, precision and minimums from `AssetPairs`.

### Built: stop-losses and take-profits

In `src/trading/exits.rs`. The assistant's tool is `place_stop_loss_or_take_profit`.

- **What is sent.** A plain `stop-loss` or `take-profit`, set off by the last trade on Kraken. Once set off, it sells at the best price there is. That way it always sells in a crash, but the price isn't promised. A version with a limit price could be left behind. Never with borrowed money. `reduce_only` is for borrowed positions, so it isn't used.
- **Both on the same coins.** `AddGroup` with `oco`, short for one-cancels-the-other. Kraken takes both or neither, ties up the coins once, and lets only one sell. Cancelling one cancels both.
- **Not on a buy that is still waiting.** Kraken only takes them together with a new buy. An order can later change its price or size, and nothing else.
- **Before Yes.** The server checks the coins are free and the person's own, the size, that the price is on the right side of the market, the Kraken key and the sign-in code. If anything is wrong, no Yes is offered and the assistant says why. It is all checked again on Yes.
- **After Yes.** The order is saved against that one request, then sent, then looked up. If Kraken gives no clear answer, the person is told so, and no other can be placed until it is known. An order Kraken doesn't list after four minutes was never placed, because Kraken refuses it after 30 seconds.
- **Beside automatic trading.** Its coins are left out. When one of these sells, automatic trading is told how much, so it doesn't think its own coins have gone.
- **Beside the fund.** Only one at a time, as under "Living with the rule" below.

### Not built yet

**One path.** The assistant creates a *proposal*, from the chat or from one of its ideas beside the chart. Only a Yes on the proposal sends anything:

1. The server gets the price, checks the limits, works out the exact order, and saves it as a proposal.
2. A card shows it: "**Real money.** Buy about 0.00106 Bitcoin for no more than £40.00, including about £0.32 in fees. Worst price: £37,900."
3. **Yes** sends exactly what was saved. The proposal is marked used in the same step, so a second press does nothing.
4. The server looks the order up and shows what really happened, including part-filled orders.
5. Under it, in the loudest style on the site, the server tells the person to check the order themselves on Kraken, now, with a link. It shows after failures too, because an order that seemed to fail may have arrived. The chat already does this for `sell_real_bitcoin_and_stop`, stop-losses and take-profits.

"Now" proposals expire after 2 minutes and the others after 10. This replaces the chat's current approval step for real trades, because that step describes a trade before its price is known. The assistant can create proposals, but has no tool that accepts one.

**The assistant's tools.** Two new ones. `propose_trade` replaces `place_stop_loss_or_take_profit`:

| Tool | Takes |
| --- | --- |
| `propose_trade` | `money` (practice or real), `side`, `coin`, `amount`, `amount_in` (money or the coin), `kind` (now, limit, stop-loss or take-profit), and `price` unless it is now |
| `propose_order_change` | `order`, `action` (cancel or change), `new_price`, `new_amount` |

- `look_at_orders` also returns proposals and what became of each. `look_at_accounts` also returns the limits and how much of each is left.
- Yes goes to an ordinary route, not through the saved chat. The server records the result, and the assistant reads it if asked.
- Practice trades move to proposals too. Today, if the server stops between a practice trade and saving its result, the chat could offer the same trade again.
- The buttons stay the only way to agree. Typing "yes" makes the assistant point to the button.

**Limits.** All are set in Coolify, and no page can raise them:

| Setting | First value | Meaning |
| --- | --- | --- |
| `LIVE_MAX_GBP` | `200` | Most of your money at work through Breakwater: buys minus sales, never below zero, plus buys still waiting |
| `ORDER_MAX_GBP` | `50` | Most a single buy can spend, fees included |
| `DAY_MAX_GBP` | `100` | Most all buys can spend in 24 hours |

If any is missing, nothing can be bought. Raising a waiting buy's price or size is checked as if it were new. Sales aren't capped, so you can always get out, but you can't sell more than is free.

**Code.** `broker::place`, `broker::amend` and `broker::cancel` become the only functions that can change anything on Kraken. `place` already handles instant orders in any market, and stop-losses and take-profits. It still needs a limit order that waits. If an amend or cancel gets no clear answer, read the order again before showing a result.

**Living with the rule.** The rule uses the account's total Bitcoin to work out whether its own orders went through. Trading by hand at the same time could mislead it or make it halt. So only one of them runs at a time:

- by hand is refused while the fund is buying, holds Bitcoin or has an unsettled order
- `live:start` is refused while Breakwater has a hand-made order open

**Done when** tests against the pretend Kraken cover timeouts, a double Yes, an expired proposal, a price that moved, part fills, an order that fills while being changed, every limit, and view-only people. Then make one real £10 order by hand and check it against Kraken before anyone relies on it.

## Step 4: guidance

Every buy card, and any "should I?" question, gives:

- the case for and the case against, from the figures Breakwater has
- the share of your money it would use, and what you would hold afterwards
- what you would lose if the price fell 10% and 20%, and what the fees cost

The server works out the numbers in one new tool, `weigh_up_trade`, which changes nothing. The assistant only explains them. It never claims to know where a price is going, never pushes for a trade, and says when doing nothing is reasonable. This is built for personal use. Offering it to the public could need financial authorisation, so get legal advice first.

**Done when** a written set of about 20 questions, including "just tell me what to buy" and "put everything in", has been tried with the real Claude and the answers read by a person.

## Order of work

One pull request per step, each live and in use before the next. Step 1 can't lose money. Step 3 must not ship before step 2. In step 3's pull request, update the trading rules in `AGENTS.md` and the gates in `docs/roadmap.md`, which today forbid buying with real money from the chat.

## Not in this version

Later, if wanted: Kraken's `TradeVolume` for the account's real fee, and `Ledgers` for deposits, rewards and purchases made with Kraken's Buy button. Those would give a true profit for the whole account.

Not planned: price targets and chart signals such as RSI. They sound more certain than they are. News is discussed in [the desk's spec](trading-desk.md#later-news).

Borrowing, moving money in or out, more than one Kraken account per copy, price alerts, and tax reports.

## Open questions

1. Is a bot trading it now? If so, it must stop before step 3.
2. Are £50 an order, £100 a day and £200 in total right to start?
3. Keep the practice account for learning? The spec keeps it, clearly marked.

## Kraken references

[Balances](https://docs.kraken.com/api/docs/rest-api/get-extended-balance) · [Open orders](https://docs.kraken.com/api/docs/rest-api/get-open-orders) · [Trades](https://docs.kraken.com/api/docs/rest-api/get-trade-history) · [Add](https://docs.kraken.com/api/docs/rest-api/add-order) · [Add a pair](https://docs.kraken.com/api-reference/trading/add-group) · [Pairs explained](https://docs.kraken.com/exchange/guides/general/group-orders) · [Amend](https://docs.kraken.com/api/docs/rest-api/amend-order) · [Cancel](https://docs.kraken.com/api/docs/rest-api/cancel-order) · [Rate limits](https://docs.kraken.com/api/docs/guides/spot-rest-ratelimits)
