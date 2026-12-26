# Spec: the trading desk

Turns the home page into a trading assistant: live candles, a chosen set of markets, and an assistant that comments every ten minutes and suggests changes to orders. It only reads and suggests. Real orders are placed by [automatic trading](kraken-account.md#automatic-trading), and by [asking in the chat](kraken-account.md#step-3-change-trades).

The point of Breakwater is to stop people losing money through emotional decisions. When a feature could excite or calm, it calms. "Nothing to do" is a normal, good answer and looks like one.

## Decisions

- **No order form.** Every order starts with the assistant. A person only presses Yes or No.
- **After every real order, a strong warning** tells the person to check it themselves on Kraken. The server writes it, never the assistant.
- **One currency at a time:** pounds, dollars or euros. It decides which markets show. Account totals stay in pounds.
- **Everyone shares** the currency, the markets and the comments, like the account itself. View-only people can look at any watched market but can't change the list.
- **Few words.** Labels and figures before sentences. If the page already shows it, nothing repeats it.
- **Kraken's name, never its logo, artwork or exact colours.** The badge says "Kraken Edition" and the footer says Breakwater is independent.

## Page

A switch at the top shows either the market, which comes first, or your account, which is holdings, waiting orders and the account's own trades. The rule is below both.

For the market, wide screens fit everything at once in three columns: markets above the market's latest trades, the chart above posts from X, and the assistant with the Ask button at its foot. Narrow ones stack them: chart, assistant, markets, trades, posts.

**Markets.** Each watched coin: name, last price, change since midnight UTC, and a bar showing where the price sits between today's low and high. Choosing one opens it in the chart. "Choose markets" opens a searchable list, most traded first, up to 12 coins. A coin with no market in the chosen currency stays in the list, marked as not available.

**Chart.**

- Candles with volume, from Kraken's `OHLC`. 15 minutes, 1 hour (first), 4 hours, 1 day or 1 week each.
- Open, high, low and close for the candle under the pointer, or the newest.
- The account's waiting orders in this market as labelled lines, and its own trades as arrows.
- "How to read this" explains the chart in a short list.
- Drawn with TradingView's Lightweight Charts (Apache 2.0). Its logo link stays on the chart and its notice goes in the footer.

**Your account.** Cards in three groups. Each coin has one colour everywhere, and an icon says what happened: a shield for a stop-loss, an arrow in for bought, an arrow out for sold. Green and red mean only gain and loss, and always come with "Up" or "Down".

- What you own: value, gain or loss, amount, cost, and how much is tied up in orders. "Cost about" means some was paid in another currency.
- Waiting orders: what sets it off, how far away that is, the amount and the date.
- Latest trades: total, amount, price, fee, date and what was behind it.
  - A solid label means it happened by itself: Breakwater's rule, Kraken's own automation, a stop-loss or take-profit, or Kraken closing it.
  - An outlined one means a person did it: "You asked Breakwater" or "Placed on Kraken". Kraken doesn't say whether that last kind was by hand or another app.
  - On the chart these are "Auto sold" and "You sold".

**Settings, Appearance.** Light, dark or matching the device, which is where it starts. The choice stays on that device. The layout is the same in both, so nothing moves when a device changes at sunset. Then six colour pickers: buttons, the assistant and markers, cash, Bitcoin, Ethereum and other coins.

- Each person's choices are their own, so people with read-only access can use it too.
- It starts with electric blue and orange, checked for colour blindness. "Use the original colours" goes back to them.
- Text on a colour turns black or white. Coloured text and lines get lighter on a dark page and darker on a light one, so any choice stays readable.
- Green, red and the warnings can't be changed.

**Assistant panel.** Mood, one headline, one or two sentences, then up to three ideas. Each idea says what would change, why, and what could go wrong. "Ask about this" opens the chat with the idea filled in. Earlier comments are folded away. Full-access people can pause it.

"Check with" opens Grok or ChatGPT in a new tab with a question about today's news, which Claude's comments can't see. The question holds only coin names and their moves, and asks whether doing nothing is just as good. Neither company documents these links, so they may stop filling in the question one day.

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
    canShowPosts: boolean; // false when there is no X key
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
// `account.orders` and `account.trades` gain `code`, and orders gain `now`, the price to compare with.
// Trades also gain `origin`: rule, asked, bot, stop-loss, take-profit, liquidation, outside, or null.
```

| Route | Does |
| --- | --- |
| `GET /watchlist` | `{ quotes: { code, name, available, price, open, high, low, change, decimals }[] }` in list order. Figures are for today, from midnight UTC, and `null` when not available. `change` is a percentage. Also notes that someone is looking |
| `PUT /watchlist` | Takes `{ currency, coins }`. Redirects back |
| `GET /markets` | `{ markets: { code, name }[] }` in the chosen currency, most traded first |
| `GET /markets/{code}?interval=60` | `{ candles: [time, open, high, low, close, volume][], trades: { time, side, price, amount }[], decimals }`. Candles oldest first, trades newest first. Intervals: 15, 60, 240, 1440, 10080 |
| `PUT /briefings` | Takes `{ on }`. Redirects back |
| `GET /posts` | `{ posts: { id, time, name, username, picture, parts: { text, link }[] }[] }`, newest first |

The page asks for quotes, candles and trades every 20 seconds, only while it is visible. The server keeps each answer for a few seconds, so many viewers cost Kraken no more than one.

## Posts from X

A card shows the newest posts about the watched coins: three at first, the rest folded away.

- **Only from chosen news sites** (`X_ACCOUNTS`), not from everyone. An open search for a coin is mostly scams and hype, which is what Breakwater is meant to protect people from.
- **Never given to the assistant or the regular comments.** Posts are untrusted text. Only the separate reader that searches the news sees them.
- **X's display rules:** the text exactly as written with its links working, the author's name and picture, the time, X's logo and a link to the post. Paid promotions are left out.
- **Nothing is stored** beyond a 30-minute cache, so a post deleted on X goes from here too.
- **Cost.** X charges $0.005 for a post and $0.01 for an author, once each a day. The server asks for ten posts at most every 30 minutes, and only while someone has the page open. Three hours a day is at most about $11 a month, and open all day and night at most about $75. Set a spending limit in X's console.

To connect it, put a key from [console.x.com](https://console.x.com) in `X_BEARER_TOKEN`.

## News in the chat

The assistant behind the Ask button can search the news (`search_news`). The regular comments still can't.

- **A separate reader does the searching.** It is given only the question and the news sites' posts from X, so web pages and posts never meet the account or a tool that trades. The assistant sees its short summary, and every trade still needs a person's Yes.
- **Sources come from the search itself** and are listed under the answer. For a post on X that is only its author and link, so its text isn't kept.
- **X is optional.** Without a key, or if X fails, only the web is searched. A question about one coin fetches up to ten posts about it, kept for 30 minutes like the card's.
- **Cost.** Anthropic charges $0.01 a search, with at most three each time, plus the usual cost of reading the results. It searches only when someone asks a question that needs it.

## Kraken's terms

Kraken offers its API for trading your own account. Its [terms](https://www.kraken.com/gb/legal/global-terms) also bar third-party apps that interact with its content without written consent. Private use of your own account is one thing. Ask Kraken before giving or selling this to anyone else.
