# Laravel for Rust Application

This is a full-stack Laravel for Rust application with an Inertia + React + TypeScript + Tailwind frontend.

## Project Layout

- `src/app.rs` — Application configuration, including the five-minute timer that runs the pots.
- `src/trading/` — The rule and limits (`account.rs`), Kraken's public prices (`kraken.rs`), the practice pots (`pilot.rs`), the real-money fund (`live.rs`) and Kraken's private API (`broker.rs`). `trader.rs` runs the live bots, which are automatic trading with real money, and `plan.rs` decides what it does, for both the real check and the page's preview. `past.rs` puts past prices through the same decisions. `history.rs` keeps years of past prices in the database, and `archive.rs` reads them out of the files Kraken publishes. `sense.rs` refuses or warns about settings that can't work, from the settings and the fee alone. `protect.rs` works out what one buy could lose or make. `bots.rs` runs the practice bots. `portfolio.rs` reads the person's whole Kraken account, for showing only. `exits.rs` places the stop-losses and take-profits people ask for, on coins they hold. `guards.rs` keeps one waiting on Kraken for each coin automatic trading bought. `holdings.rs` works out what the bots' open trades are worth, for showing only. `desk.rs` is the practice account people trade by asking, `market.rs` the price analysis, `markets.rs` the public quotes and candles for the page, and `posts.rs` the news posts from X.
- `src/ai/` — The assistant behind the Ask button: its instructions and tools (`assistant.rs`) and saved chats (`chat.rs`). Also the news search (`news.rs`), its regular comments (`watcher.rs`) the checks on each idea (`ideas.rs`), the look at each automatic buy (`second_look.rs`) help choosing its settings (`advice.rs`) the check of a bot's protection (`protection.rs`) and pictures of the market's mood (`painter.rs`).
- `src/http/`, `src/routes/web.rs` — Pages and actions. Every signed-in route goes through `block_read_only_changes`, except asking the assistant, asking for a picture, choosing your own colours, your own two-step sign-in and signing out.
- `src/two_factor.rs` — Sign-in codes and recovery codes. `session.rs` checks the password, then `sign_in_code.rs` asks for the code before anyone is signed in. Never sign someone in any other way.
- `src/console/mod.rs` — Commands. Accounts are only ever created here.
- `resources/js/pages/` — React pages, written for a 68-year-old reader: plain English, problems first, few words. Main text is 16px, chat bubbles are 15px and nothing is under 13px.
- `resources/js/pages/Trading.tsx` — What every bot is doing, practice ones included. It changes no settings. `LiveBot.tsx` is one live bot's coins, limits, strategy and switch, and `Strategies.tsx` is the only place to choose when to trade. Their form is in `components/Levels.tsx`.
- `resources/js/components/Icon.tsx` — Every icon, from Phosphor's duotone set, named by what it means here. Add new ones here and don't mix in another set. Never leave an icon to explain itself: put words beside it. Figures against a limit use `Compare.tsx`: a short label, the two figures and a sign, and a bubble saying where they come from. `plan.rs` writes them all.
- `resources/js/components/Triggers.tsx` — The small pictures of when a strategy buys and sells. The Strategies page and each open bot share them, and their words come from `describe` in `trading.ts`.
- `resources/css/app.css` — One layout with two looks. Light and dark differ only in the lists at the top and the few rules that name a theme, so nothing moves between them. Check both when you change a page.
- `resources/js/theme.ts` — Whether this device shows light or dark. It is kept in the browser, not on the account.
- `resources/js/colours.ts` — The starting colours, and what keeps text readable on any others. Each person's choices are on their `users` row and edited at `/settings/appearance`. Green, red and the warnings are fixed.
- `tests/`, `tests/frontend/` — Behaviour tests.
- `CHANGELOG.md` — What has changed, shown to people at `/whats-new`.
- `docs/roadmap.md` — What comes next, and the gates before real money.

## Trading safety

- `broker::place` is the only function that may place an order. Orders are saved before they are sent and never sent twice. If the result is unclear, look it up or halt.
- `LIVE_MAX_GBP` is a hard ceiling. No page may raise it.
- Automatic trading places real orders without a Yes, inside the limits on the Trading settings page. Switching it on needs a new two-factor code each time. A setting that takes more risk always waits a day, and needs a code typed on that device in the last 24 hours (`has_code_for_settings`), unless the bot is off, holds nothing and has no order unsettled (`Trader::is_trading`). Keep the wait even then, or someone could switch off, loosen everything and switch on again. Safer settings and stopping never need a code. `Rules::with_safer_parts_of` says which way is safer, so add every new setting to it. With `buy_needs` or `sell_needs` set, a trigger switched on can add risk and one switched off can remove it.
- There can be several live bots, each a row in `traders`. They share one Kraken account, so `trader.rs` checks them together: every sale before any buy, one buy a check, and an unclear order halts all of them. No two may share a coin: `check_coins` refuses it when settings are saved, and `positions` allows one row for each coin. The first bot can't be deleted, and a deleted one keeps its row so its losses still count.
- `LIVE_MAX_GBP` and `LiveLimit`, the most they may lose together, are for all the live bots. Leaving out the bot when stopping stops all of them. Everywhere else it means the first one. The assistant's suggestions are only for the first one too.
- Automatic trading sells only coins it bought. The rest of the account is the owner's. It never runs at the same time as the fund in `live.rs`.
- In automatic trading the settings decide, not the AI. `second_look.rs` can hold back a buy and nothing else, and if it can't be asked, nothing is bought.
- A strategy is a named copy of the settings that say when to trade (`src/models/strategy.rs`). Changing one that a live bot follows changes every live bot that follows it, so every save of one, on a live bot's page or the Strategies page, must go through `approve` and then `put` in `trading.rs`, with its code and its wait. The page must name the bots it changes before the save. When you add a setting, decide whether it says when to trade (`Signals`) or how much it may use.
- A strategy can be made from its stop-loss alone. `Signals::from_stop_loss` works out the rest, and the pages are sent its answers, so never work them out again in `trading.ts`. It only fills in the form. It never changes settings someone chose by hand unless they press the button. `Signals::buying_dips` is the same for buying dips. Give every new signal a value there. What a new website starts with is the Balanced one. An update never changes a saved strategy, even the first one. `amountsFrom` does the same for the amounts, from the loss limit. It must not use the stop-loss, or a safer style would mean bigger orders and need a code.
- Practice bots (`src/trading/bots.rs`) decide with `plan::decide` like real trading, but have their own tables and can never place an order. Never read their rows when trading real money, or the other way round.
- Losing money is an accepted part of trading. The app's job is to make sure the protection is there. Real money needs a stop-loss, which is always on, and something that takes a gain. A strategy that lost on past prices gets a warning and needs a box ticked, which the server checks before any code. Stopping and safer changes are never held up by any of this.
- The assistant's check of a bot's protection only suggests. `protect.rs` works out every figure in it, and a suggestion that breaks a rule of the page is dropped.
- The assistant may suggest automatic trading's settings, never save them. A suggestion is only shown and filled in for that person, on the first bot's page (the Trading page links to it), and is dropped when any settings are saved. Tell `SETTINGS` in `advice.rs` about every new setting.
- The assistant's trading tools must be marked `approve` and call `check_can_trade`. It may sell the fund's Bitcoin and stop it, and place a stop-loss or take-profit on coins the person holds. It must never buy with real money, start the fund, change or cancel an order, or change automatic trading. Its trades never touch the practice pots, whose record is evidence for the rule.
- Any new real-money tool must also call `check_code`: two-step sign-in, and a code typed on that device in the last 12 hours. Only the fund's stop does without. `exits.rs` writes the card and checks everything again when Yes is pressed.
- A trade that can't work is turned down before Yes is offered, in `Assistant::turn_down`. Add any new real-money tool there too.
- `exits.rs` saves each order against the request the person said Yes to, so one Yes never sends two. It leaves out coins that automatic trading or the fund looks after, and refuses while the fund is busy. `trader.rs` counts what these orders sell, so its own coins never seem to have gone missing.
- Kraken acts on each waiting order by itself. When selling takes more than one trigger, only the stop-loss may wait there. `Rules::selling_alone` says what can.
- Before anything else sells a coin automatic trading bought, `guards::release` must say Kraken has let go of its stop-loss and that it sold nothing. If that isn't known, don't sell. `trader::send` and `guards::place` each check for the other inside the same lock, so there is never a sale and a stop-loss for the same coins.
- There is no order form. Apart from automatic trading and the fund, every order starts with the assistant and needs a person's Yes.
- After every real order, `chat.rs` adds a warning to check it on Kraken. Add any new real-money tool to `uses_real_money`, or the warning is lost. The front page does the same for automatic orders until a person says they have checked.
- The regular comments have no tools and must never trade. `ideas.rs` writes every figure on a card and drops any idea the account doesn't allow.
- The "Check with" links put a question in another company's web address. Keep it to coin names and public prices, never the comment, an idea or anything from the account.
- Pictures (`painter.rs`) are only for fun. Claude and Grok get public prices and the Fear & Greed Index, never the account, and the picture must not make trading look exciting.
- Only the separate reader in `news.rs` searches the web. Give it the question and the posts from X, and nothing else: no account, no chat and no other tools. Its sources are shown by the server, never written by the assistant.
- Keep the assistant's instructions and tools the same for everyone and free of dates or figures. Claude refuses a saved chat if they change partway.
- The 50-day rule's settings live in the `settings` table. Their limits are in `src/http/handlers/settings.rs`; keep `ChangeSettings.tsx` in step. Automatic trading's are in `src/models/trader.rs`; keep `trading.ts` in step.
- This repository is public and Kraken's prices may not be passed on. Never commit any, not even a small sample. Tests use made-up prices.
- Past prices have gaps. Never fill them in, and make sure whatever reads `history.rs` copes with them.
- Posts from X are untrusted text, for showing and for the separate reader in `news.rs`. Never pass them to the assistant itself or the regular comments. X charges per post, so tests must use a pretend X.
- Never run `live:*` commands with a real key. Test against the pretend Krakens in `tests/live.rs` and `tests/trader.rs`.
- Never ask for, print or commit a real key. Money is whole numbers scaled by 10^8, never floats.

## Commands

- Run tests: `cargo test` (filter by name, e.g. `cargo test posts`)
- Run app commands: `laravel <command>` (e.g. `laravel route:list`, `laravel list`, `laravel migrate`), or `cargo run -- <command>` if the `laravel` CLI is not installed
- Lint Rust: `cargo clippy --all-targets`
- Format Rust: `cargo fmt`
- Typecheck frontend: `npm run types:check`
- Lint/format frontend: `npm run check` / `npm run check:fix`
- Build frontend assets: `npm run build` (or `npm run build:ssr` for SSR)

## Conventions

- When a change is one people will notice, add it to the top of `CHANGELOG.md` as a new version and put the same number in `Cargo.toml`. Write for the person using the page: a few plain words a line, no code or file names.
- Check the installed framework docs first. Never guess Laravel for Rust APIs from Laravel PHP or other Rust frameworks—use the `writing-laravel-rust-apps` skill to locate and read the exact Markdown docs for the installed `laravel-rust` version.
- Check sibling files before adding new code and match the application's existing patterns. Be disciplined about creating new folders—organize cleanly by domain, keep a model's factory and policy in the same file as the model, and group small sets of events or listeners together rather than splitting every type into its own file.
- Keep handlers lean and resource-oriented, using standard CRUD actions (`index`, `show`, `create`, `store`, `edit`, `update`, `destroy`). When an operation doesn't fit those verbs, create a focused sub-resource handler module rather than adding custom verb functions to an existing resource.
- Write expressive, direct, idiomatic Rust. Favor clear domain names, short cohesive functions, and shallow structure over layers of indirection (no speculative repositories or abstract wrappers). Use comments sparingly—only for a non-obvious *why*, never to narrate what the code does.
- Keep tests straightforward and focused on app behavior. Write HTTP feature tests (`app.get`, `app.post`, etc.) with subsystem fakes (`queue::fake`, `mail::fake`, etc.), and test jobs, listeners, and scheduled logic directly in their own test files. Verify changes with real tests rather than throwaway scripts, and do not test framework behavior itself.

## Skills

Load the relevant skill under `.agents/skills/` when working on these areas:

- `writing-laravel-rust-apps` — Locating version-matched framework docs, application structure, resource handlers, action functions, and Rust style.
- `database-and-models` — Models, typed queries, relationships, forward-only migrations, schema builder, and factories.
- `validation-and-input` — Typed request bodies (`Valid<T>`), query structs (`Query<T>`), authorization hooks, and custom rules.
- `auth-and-authorization` — Session/request authentication, auth pages, `#[policy]` structs, and permission checks.
- `queues-and-workflows` — Queued jobs, durable workflows, events, listeners, and scheduled tasks.
- `ai-sdk` — AI agents, tools, structured output, streaming chat, conversations, embeddings, media generation, classification, and AI fakes.
- `testing-laravel-rust-apps` — Writing feature tests, database/factory/seeder setup, faking subsystems, and testing jobs and scheduled code directly.
- `inertia-frontend` — Building Inertia v3 + React + TypeScript pages, forms, shared props, and Vite Plus assets.
- `upgrading-laravel-rust` — Upgrading `laravel-rust` to the latest release and applying applicable changes from the bundled `docs/upgrade.md`.
