# Changelog

The "What's new" page shows this file, newest first. Each heading is a version, a date and a short name, and the newest version matches `Cargo.toml`. The rest follows [Keep a Changelog](https://keepachangelog.com).

## 0.31.0 - 2026-12-30 - See what your bots are doing

### Added

- The Trading page now shows every bot: whether it is on, its strategy, what it has made or lost, and when it next checks.
- For each coin a bot holds, you can see what it paid, what it is worth now, and the stop-loss and take-profit waiting on Kraken. You are warned if there is no stop-loss there.
- Each bot's trades are listed with the reason for each one.
- You can try a strategy on past prices while you are changing it.

### Changed

- Each bot has its own page for its coins, spending limits, strategy and on/off switch. Open it from the Trading page.
- When to buy and sell is now chosen only on the Strategies page.
- The Bots page has gone. Practice bots are on the Trading page, under their own heading.

## 0.30.0 - 2026-12-30 - Change any strategy in one place

### Changed

- You can now change any strategy on the Strategies page, even one that real money follows. It names the bots that will change before you save.
- Riskier changes to a strategy that real money follows still need a code and wait a day, just as before.
- To rename a strategy, press “Edit name” beside its name and type over it.
- If a strategy can't be deleted because real money follows it, the page says which bot and takes you to it.

## 0.29.1 - 2026-12-30 - Warnings match what you saved

### Fixed

- After you saved a change that waits a day, the Trading page could still warn you about the old settings. The warnings are now about the settings you just saved.

## 0.29.0 - 2026-12-29 - Choose how it buys

### Added

- A strategy now starts with one question: how should it buy? Follow a rise, buy a dip, or your own mix.
- If two parts of a strategy work against each other, the page says so and has a button to put it right.
- “Try on past prices” shows the settings you use now beside the ones you are trying.

### Changed

- If settings lost money on past prices, you tick a box to use them anyway. It stays ticked until you change the settings.
- If a save also needs a code, the page asks for both at once.

## 0.28.0 - 2026-12-29 - How often would it buy?

### Added

- “Try on past prices” now says on how many days a strategy could have bought, and how often each reason to buy was met, alone and all at once. So you can see which ones rarely happen together.

## 0.27.0 - 2026-12-29 - A better starting point

### Added

- A warning when “Falls this far below its average” would make a strategy miss most dips, or sell soon after buying.

### Changed

- New websites start with the Balanced strategy, which takes profit at 16% and can be used with real money. Your saved strategies haven't changed.

## 0.26.0 - 2026-12-29 - Fewer codes

### Added

- The front page says when riskier settings are waiting to start, and lets you cancel them.

### Changed

- A code you type now counts for 24 hours when you change trading settings on the same device.
- A bot that is off and holds no coins needs no code to change its settings.
- Riskier settings still wait a day before they start. Switching on real trading still needs a new code every time.

## 0.25.1 - 2026-12-29 - A warning you can answer

### Fixed

- When settings lost money on past prices, the page now says which button saves them anyway.
- A mistyped code no longer brings that warning back. Type the next code and press again.
- Your code stays in the box unless it was wrong.

## 0.25.0 - 2026-12-28 - A clearer view of your money

### Changed

- The market, your account and settings share one menu.
- Your watched coins sit above the chart.
- See how much of your Kraken balance is in cash and how much is in coins.
- Dark mode uses indigo. Light mode uses white panels and blue buttons.

## 0.24.0 - 2026-12-28 - Simpler bots and strategies

### Added

- Each reason to buy or sell on the Strategies page has a small picture of what the price does.
- Open a bot to see when it buys and sells, its limits and its latest trades.

### Changed

- Careful, Balanced and Bold are now three big choices at the top of a new strategy, each showing where it takes profit and where it stops a loss.
- A new strategy shows pictures of all its buy and sell triggers as you make it. Press "Advanced" to change any of them in a window of their own.
- The Bots page shows a card for each bot, with its name, its strategy and whether its money is real or practice.
- Press "New bot" to open the form in a window of its own.
- What an order could make or lose is now one small table, and the settings worked out for you are a short row of figures.

## 0.23.0 - 2026-12-28 - Pick a style and an amount

### Added

- Pick a style: Careful, Balanced or Bold. One press fills in the whole strategy.
- Type the most you are happy to lose. The max order and the most it spends in a day are worked out from it.
- See about how many losing trades in a row it would take to lose that much.

### Changed

- Amounts you chose by hand stay as they are until you press "Work them out for me".

## 0.22.0 - 2026-12-27 - A strategy from one number

### Added

- Make a strategy from one number: how far a coin may fall before it is sold. The rest is worked out and shown below it.
- Press "Change each one yourself" to set any part by hand, as before.
- If you chose your settings by hand, "Work them out for me" fills in the rest from your stop-loss. Nothing changes until you save.

## 0.21.1 - 2026-12-27 - Chat bubbles

### Changed

- Your questions and the assistant's answers are in chat bubbles, yours on the right, in slightly smaller text.

## 0.21.0 - 2026-12-27 - Choose how many triggers it takes

### Added

- Choose how many buy triggers must be met: all of them, or any 1, 2 or 3.
- Choose how many sell triggers must be met. Any one is still the usual. The stop-loss always sells by itself.
- "% Crypto" and "% Fiat" always add up to 100. Change one and the other follows.
- New bots start in the currency you have the most free cash in. The Trading page says so if yours is another one.

### Changed

- Shorter names on the Trading page, such as "Max order", "Buy triggers" and "Sell triggers".
- "Next check-in" shows each reason as two figures, such as "2.2% < 10%", in place of a sentence.
- Press the figures, or point at them, to see where they come from.

## 0.20.0 - 2026-12-27 - Several live bots

### Added

- Have up to six bots that trade real money, each with its own strategy, coins, amounts and stop-loss.
- No two live bots can trade the same coin.
- Set the most they may lose between them. If they reach it, they all stop buying.
- "Stop all buying", on the Bots page, stops every live bot at once.
- A new live bot is added switched off. Switching it on needs a code from your phone.

### Changed

- Your bot from before is now called "First bot". Its settings and trades haven't changed.
- If two live bots follow the same strategy, changing it changes both. You are told before you save.

## 0.19.0 - 2026-12-27 - Make and change strategies in one place

### Added

- Press "New strategy" on the Strategies page to make one, with its own name and settings.
- Press "Change" on a strategy to edit it there. It tells you which practice bots use it.

### Changed

- The strategy your real money follows is still changed on the Trading page, with its code and its wait.

## 0.18.0 - 2026-12-27 - Today as a picture

### Added

- "Paint", beside the Ask button, turns today's market into a picture with a few lines of prose. It is just for fun.
- The scene and style are picked at random, so no two are alike. Save the ones you like, because they aren't kept.

## 0.17.0 - 2026-12-26 - Automatic trading protected on Kraken

### Added

- Each coin automatic trading buys now gets a stop-loss that waits on Kraken. It works even when this website is down.
- If your settings have a take-profit, that waits there too. Only one of them can ever sell.
- The Trading page shows what is waiting, and at what price.

### Changed

- "Stop, and leave the coins to me" also cancels those orders on Kraken.

## 0.16.0 - 2026-12-26 - Stop-losses and take-profits

### Added

- Ask the assistant for a stop-loss on coins you hold. Kraken sells them if the price falls to a level you choose.
- Ask for a take-profit too. Kraken sells if the price rises to a level you choose.
- Ask for both together on the same coins. Only one of them can ever sell.
- Not sure what price to pick? Ask. It suggests levels from how much the coin usually moves, and you decide.
- You see the amount, the price and what you would get, and nothing happens until you press Yes.
- They wait on Kraken, so they work even when this website is down.
- You need two-step sign-in, and a code typed in the last 12 hours.

## 0.15.0 - 2026-12-26 - Practice bots and protection

### Added

- Practice bots. Each follows a strategy with pretend money, at real prices. Run up to 12.
- Before you start one, you see its profit, loss and break-even point in pounds. The assistant checks how well it is protected and suggests changes.
- Every bot is tried on past prices first. You are told if it lost money, if there isn't enough evidence, if there are reasons to doubt it, or if it held up. Even the best answer may still lose money.
- Years of past prices, some back to 2013, followed hour by hour. They need loading once on the server.
- Warnings before you save settings that probably won't do what you want.

### Changed

- Settings that can't work are refused, such as a gain too small to cover the fees.
- Real money now needs a way to take a profit, as well as its stop-loss. If a strategy lost on past prices, you are warned first.
- The practice pots have left the front page.

### Fixed

- "Cancel these" now always works, and keeps anything that is already safer.

## 0.14.0 - 2026-12-26 - Strategies

### Added

- Save when to buy and sell as a strategy, with a name. Your settings now are the first one.
- Settings has a Strategies page. Copy, rename or delete them, and compare them all on past prices.
- Choose a strategy on the Trading page to fill in its settings. Nothing changes until you press Save.
- Changing the strategy in use changes automatic trading too, and the page says so first. More risk still needs a code and a day.

## 0.13.0 - 2026-12-25 - Light and dark

### Added

- A light look and a dark one. It matches your device, or you can choose under Settings, Appearance.
- A new icon in the browser tab and on your phone.

### Changed

- Every page has finer lines, softer colours and rounder corners, and fits more on the screen.
- Market trades are now under the list of markets, and the posts are under the chart.

## 0.12.0 - 2026-12-25 - Help with the settings

### Added

- "Help me choose" on the Trading page. The assistant asks what suits you, then suggests settings and says why.
- Its suggestions are filled in for you to look at. Nothing changes until you press Save.
- "Try on past prices" shows what your settings would have made or lost over the last 17 months.

### Fixed

- On a phone, one setting's name was hidden behind its number.

## 0.11.0 - 2026-12-25 - Trading settings

### Added

- Settings now has a Trading page. Choose how much it may risk, and what makes it buy or sell.
- "Next check-in" shows what it would do, and why, while you change the settings.
- Automatic trading with real money, inside your limits. It is off until you switch it on with a code from your phone.
- A setting that takes more risk needs a code, and starts a day later. Safer ones start at once.
- After each automatic trade, the front page asks you to check it on Kraken.

## 0.10.0 - 2026-12-25 - Ask about the news

### Added

- The assistant can now search the news, on the web and on X. It lists where each answer came from.
- X needs connecting first. Until then, it searches only the web.

## 0.9.0 - 2026-12-25 - A second opinion

### Added

- Buttons in the market assistant to check the news with Grok or ChatGPT.

## 0.8.0 - 2026-12-25 - A switch and icons

### Added

- A switch at the top of the page, between the market and your account.
- Icons on every page, beside headings, buttons and labels.
- Each coin's own badge in the list of markets and on the chart.

## 0.7.0 - 2026-12-25 - A list of changes

### Added

- This page, so you can see what has changed.

## 0.6.0 - 2026-12-25 - Two-step sign-in

### Added

- Two-step sign-in, under Settings. After your password, you type a code from your phone.
- Ten recovery codes, in case you lose your phone.

## 0.5.0 - 2026-12-25 - Cards and colours

### Added

- Cards for your coins, waiting orders and trades.
- Your own colours, under Settings.
- Labels showing which trades a person made and which happened by themselves.
- Posts about your coins, once X is connected.

### Changed

- The Ask panel slides in from the right.
- Shorter wording throughout.

### Fixed

- What you paid for a coin no longer goes missing.

## 0.4.0 - 2026-12-24 - The trading desk

### Added

- A live price chart, from 15 minutes to a week.
- A list of up to 12 coins to watch, in pounds, dollars or euros.
- A market assistant that comments about every ten minutes and sometimes suggests an order.
- A reminder to check Kraken yourself after every real order.

### Changed

- Gains and losses now include trades in dollars and euros.

## 0.3.0 - 2026-12-24 - Your Kraken account

### Added

- Your Kraken account on the page: its value, coins, waiting orders and latest trades.

### Changed

- The assistant knows about fees, gains and losses, and today's prices.
- It says first when it can't do something.

## 0.2.0 - 2026-12-24 - The assistant

### Added

- The Ask a question button, answered by Claude.
- Practice trades when you ask for them. Nothing is traded until you press Yes.
- Trading settings you can change on the page.

## 0.1.0 - 2026-12-23 - The first version

### Added

- Two practice pots that follow Bitcoin's 50-day average.
- A loss limit that sells everything.
- A real-money fund, switched off to begin with.
