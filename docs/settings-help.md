# Help choosing the trading settings

An AI helps someone choose automatic trading's settings, by asking about them, trying values and explaining the choice. **It suggests and a person saves.** It can never save, trade, or switch trading on or off.

| Step | What it adds | State |
| --- | --- | --- |
| 1 | Past prices, suggestions on the first bot's page, and the Ask button using both | Built |
| 2 | Sign-in for outside apps | Planned |
| 3 | A connector for Claude and ChatGPT | Planned |

## Step 1: inside Breakwater

### Trying settings on past prices

`trading/past.rs` puts past days through `plan::decide`, the same function that makes the real decisions.

- Every test covers the same days, so two sets of settings can be compared. Kraken gives 720 finished days, and the first 200 are kept back for the longest average. That leaves about 17 months.
- It starts with the account's total as cash. It pays Kraken's fee each way and buys a little above the price.
- It is compared with buying the same amount of the same coins on the first day and keeping them.

It also counts the days each buy trigger was met, the days enough of them were met together, and the days it could have bought. Those counts leave out the limits and the wait between trades. A day without prices isn't counted, nor is a coin without enough history. A buy that would be sold again at once doesn't count, because it is never made.

What it leaves out, which the page and the assistant both say:

- It looks once a day, at the finishing price. The real thing looks every five minutes, so it reacts to moves inside a day.
- The assistant holding back a buy, today's coins in the account, and changes in the exchange rate.
- It proves little. Settings picked because they did best here usually did so by luck.

This is not the test the [roadmap](roadmap.md#gates-for-real-money) asks for before using more money. That needs prices nobody has tuned the settings on.

### Suggestions

- Each person has at most one, with a reason for every change. It is theirs alone.
- It goes when anyone saves settings, when they turn it down, or after a week. An old one must not undo a newer change.
- The page fills it in and marks what would change. Nothing counts until they press Save, and the usual rules apply: more risk waits a day, and may need a code.

### The assistant's tools

| Tool | What it does |
| --- | --- |
| `look_at_trading_settings` | Every setting: its value, meaning, range and safer direction. Also the account's total and each coin's share |
| `try_trading_settings` | What some values would do at the next check, and would have done on past prices, beside the settings now |
| `suggest_trading_settings` | Puts values on the first bot's page with a reason for each. Refused for view-only logins |

All three are in `ai/advice.rs` and know nothing about the chat, so step 3 can offer the same ones.

## Step 2: sign-in for outside apps

Breakwater is its own OAuth server. The framework has no support for this, so it is the largest part and needs the most care.

1. The app sends the person to `/connect`. They sign in as usual, two-step code included.
2. A page names the app and says what it will see and do. They press Allow.
3. The app gets access that lasts an hour and a renewal that works once. Only hashes are stored.

- Follow the [MCP authorization rules](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization): both discovery documents, PKCE with S256, exact return addresses, and tokens that are only good here.
- Apps identify themselves with a client ID metadata document. Accept only Claude's and ChatGPT's addresses. Open registration is deprecated, and it would let strangers register.
- One permission: look at the settings and suggest. An app's access never works on the website's own pages.
- Settings lists connected apps, each with a Disconnect button. A new password or a two-step reset disconnects them all.

## Step 3: the connector

`POST /mcp`, using the official `rmcp` crate if it fits the framework's router. It answers the 2026-07-28 version of the protocol and the one before, because Claude's own guide still points to the older one.

- The three tools above. The two that only look are marked read-only, so the app asks before it suggests.
- A short version of the assistant's own instructions: ask about the person first, start from what they could lose, promise nothing.
- The account's total and shares go to whichever company runs the app. The Allow page says so.

| | Claude | ChatGPT |
| --- | --- | --- |
| Plans that can add it | All. Free allows one | OpenAI lists only Business, Enterprise and Edu |
| Phone | Yes, once added on the website | No |

Checked on 25 December 2026. Check again before starting, as both change often.

## Tests

- Past prices: exact sums on a small made-up market, and that it agrees with `plan::decide`.
- A suggestion changes no setting, and disappears when settings change.
- Every range the assistant is told matches the ones the server enforces.
- Steps 2 and 3 use a pretend app: a wrong return address, a reused code, a reused renewal, an expired token, a token for another site, and a view-only login must all be refused.
