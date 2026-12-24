# Spec: the trading desk

Turns the home page into a trading assistant: live candles, a chosen set of markets, and an assistant that comments every ten minutes and suggests changes to orders. It only reads and suggests. Placing real orders is step 3 of [the Kraken spec](kraken-account.md).

The point of Breakwater is to stop people losing money through emotional decisions. When a feature could excite or calm, it calms. "Nothing to do" is a normal, good answer and looks like one.

## Decisions

- **No order form.** Every order starts with the assistant. A person only presses Yes or No.
- **After every real order, a strong warning** tells the person to check it themselves on Kraken. The server writes it, never the assistant.
- **One currency at a time:** pounds, dollars or euros. It decides which markets show. Account totals stay in pounds.
- **Everyone shares** the currency, the markets and the comments, like the account itself. View-only people can look at any watched market but can't change the list.
- **Kraken's name, never its logo, artwork or exact colours.** The badge says "Kraken Edition" and the footer says Breakwater is independent.

## Page

Wide screens show three columns: markets, chart, assistant. Narrow ones stack them: chart, assistant, markets. Below come holdings, waiting orders and the account's own trades, then the rule.

**Markets.** Each watched coin: name, last price, change since midnight UTC, and a bar showing where the price sits between today's low and high. Choosing one opens it in the chart. "Choose markets" opens a searchable list, most traded first, up to 12 coins. A coin with no market in the chosen currency stays in the list, marked as not available.

**Chart.**

- Candles with volume, from Kraken's `OHLC`. 15 minutes, 1 hour (first), 4 hours, 1 day or 1 week each.
- Open, high, low and close for the candle under the pointer, or the newest.
- The account's waiting orders in this market as labelled lines, and its own trades as arrows.
- The market's latest trades underneath.
- "How to read this" explains a candle in three sentences.
- Drawn with TradingView's Lightweight Charts (Apache 2.0). Its logo link stays on the chart and its notice goes in the footer.

**Assistant panel.** Mood, one headline, two to four sentences, then up to three ideas. Each idea says what would change, why, and what could go wrong. "Ask about this" opens the chat with the idea filled in. Earlier comments are folded away. Full-access people can pause it.

## Comments and ideas

- A timer checks every minute. It asks Claude only if commenting is on, the last comment is ten minutes old, and someone has had the page open and visible in the last three minutes. Nobody looking means nothing spent.
- Claude is given the figures, already worked out: watched markets and anything held, recent moves, balances, waiting orders with their distance from the price, the last comment, and the Fear & Greed index from alternative.me, credited beside the figure.
- It can suggest opening, changing or cancelling an order, stop-losses and take-profits included. It returns the parts, not the words: action, order, coin, side, kind, amount, price, why and risk.
- **The server checks every idea and writes what it would do.** It drops an idea if the order doesn't exist, the coin isn't free to sell, the cash isn't there, the amount is below Kraken's minimum, or the price is on the wrong side of the market.
- It never predicts, never chases a move, and most of the time suggests nothing.

## Data

Money leaves the server as plain numbers, for showing only. Failures return `{ "message": "…" }` in words fit to show.

New on Home:

```ts
watch: {
    currency: string; // GBP, USD or EUR
    currencies: string[];
    coins: string[]; // Kraken codes, such as XBT
    commenting: boolean;
    canComment: boolean; // false when there is no Claude key or no Kraken account
};
briefings: {
    id: number;
    time: number; // UTC seconds
    mood: 'calm' | 'rising' | 'falling' | 'jumpy' | null;
    headline: string;
    comment: string;
    ideas: { coin: string; title: string; detail: string; why: string; risk: string }[];
    sentiment: { value: number; label: string } | null; // 0 to 100
    problem: string | null; // why this check failed; the rest is then empty
}[]; // newest first, at most 6
// `account.orders` and `account.trades` gain `code`.
```

| Route | Does |
| --- | --- |
| `GET /watchlist` | `{ quotes: { code, name, available, price, open, high, low, change, decimals }[] }` in list order. Figures are for today, from midnight UTC, and `null` when not available. `change` is a percentage. Also notes that someone is looking |
| `PUT /watchlist` | Takes `{ currency, coins }`. Redirects back |
| `GET /markets` | `{ markets: { code, name }[] }` in the chosen currency, most traded first |
| `GET /markets/{code}?interval=60` | `{ candles: [time, open, high, low, close, volume][], trades: { time, side, price, amount }[], decimals }`. Candles oldest first, trades newest first. Intervals: 15, 60, 240, 1440, 10080 |
| `PUT /briefings` | Takes `{ on }`. Redirects back |

The page asks for quotes, candles and trades every 20 seconds, only while it is visible. The server keeps each answer for a few seconds, so many viewers cost Kraken no more than one.

## Later: news

Not built. X charges $0.005 for each post read, so ten posts every ten minutes for three hours a day is about $27 a month. News feeds from sites such as CoinDesk may be free, but each has its own terms to check first. Whatever the source, news is untrusted text: it may inform a comment, never act as an instruction, and always shows its link.

## Kraken's terms

Kraken offers its API for trading your own account. Its [terms](https://www.kraken.com/gb/legal/global-terms) also bar third-party apps that interact with its content without written consent. Private use of your own account is one thing. Ask Kraken before giving or selling this to anyone else.
