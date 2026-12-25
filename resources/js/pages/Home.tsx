import { Link, router, usePoll } from '@inertiajs/react';
import { useState, type ReactNode } from 'react';

import { palette, type Colours } from '../colours';
import Account, { accountProblems, type KrakenAccount } from '../components/Account';
import Ask, { type Draft } from '../components/Ask';
import AutomaticProblems, { type AutomaticTrading } from '../components/Automatic';
import Brand from '../components/Brand';
import type { Briefing } from '../components/Briefing';
import ChangeSettings from '../components/ChangeSettings';
import Desk, { type Watch } from '../components/Desk';
import Icon, { type Shape } from '../components/Icon';
import Problem from '../components/Problem';
import Summary from '../components/Summary';
import { date, pounds, when } from '../format';

interface Day {
    day: number;
    close: number;
    average: number;
}

interface Pot {
    size: number;
    start: number;
    value: number;
    cash: number;
    bitcoin: number;
    locked: boolean;
    maxDrop: number;
    lockAt: number;
    since: number;
}

interface Trade {
    id: number;
    size: number;
    time: number;
    side: string;
    amount: number;
    fee: number;
}

interface Live {
    start: number;
    value: number;
    cash: number;
    bitcoin: number;
    floor: number;
    since: number;
    updated: number;
    stale: boolean;
    buying: boolean;
    stopped: boolean;
    halted: boolean;
    problem: string | null;
    trades: Trade[];
}

interface Practice {
    start: number;
    value: number;
    cash: number;
    bitcoin: number;
    since: number;
    trades: Trade[];
}

export interface Rules {
    averageDays: number;
    checkMinutes: number;
    maxLoss: number;
    feePercent: number;
    practiceSlipPercent: number;
    real: {
        size: number;
        limit: number | null;
        buySlipPercent: number;
        sellSlipPercent: number;
        buysPerDay: number;
    };
}

export interface Props {
    /** Null until this person chooses some. */
    colours: Colours | null;
    rules: Rules;
    account: KrakenAccount | null;
    live: Live | null;
    desk: Practice | null;
    automatic: AutomaticTrading;
    watch: Watch;
    briefings: Briefing[];
    name: string;
    canChange: boolean;
    buying: boolean;
    stopped: boolean;
    floor: number;
    updated: number | null;
    stale: boolean;
    signal: (Day & { rising: boolean }) | null;
    market: Day[];
    pots: Pot[];
    trades: Trade[];
}

const dollars = (amount: number) => '$' + amount.toLocaleString('en-GB', { maximumFractionDigits: 0 });
// Kraken's days are UTC days, so name them in UTC.
const marketDay = (time: number) => when(time, { day: 'numeric', month: 'long', timeZone: 'UTC' });

function greeting(): [Shape, string] {
    const hour = new Date().getHours();
    if (hour < 12) {
        return ['morning', 'Good morning'];
    }
    return hour < 18 ? ['afternoon', 'Good afternoon'] : ['evening', 'Good evening'];
}

function headline({ account, live, pots, buying }: Props) {
    if (account) {
        return account.checked ? `You have ${pounds(account.total)} on Kraken.` : 'Reading your Kraken account.';
    }
    if (live) {
        return live.bitcoin > 0 ? "You're holding some Bitcoin." : 'Your money is waiting in cash.';
    }
    if (!pots.length) {
        return buying ? 'The practice run is about to start.' : 'Nothing is running yet.';
    }
    return pots.some((pot) => pot.bitcoin > 0) ? "You're holding some Bitcoin." : 'Your money is waiting in cash.';
}

function liveProblems(live: Live | null) {
    const found: string[] = [];
    if (!live) {
        return found;
    }
    if (live.halted) {
        found.push(`Real trading has halted and needs checking. ${live.problem}`);
    } else if (live.problem) {
        found.push(`The last real money check didn't finish. ${live.problem}`);
    }
    if (live.stale) {
        found.push('The real money figures are out of date.');
    }
    if (live.halted && live.bitcoin > 0) {
        found.push('No Bitcoin is being sold while it is halted. To get out sooner, sell on Kraken itself.');
    } else if (live.stopped) {
        found.push(
            live.bitcoin > 0
                ? 'Real trading is stopped. The last Bitcoin is being sold.'
                : 'Real trading is stopped. Everything is in cash.',
        );
    } else if (!live.buying) {
        found.push('Real buying is paused. Bitcoin already held will still be sold when the rule says so.');
    }
    return found;
}

function problems({ stale, updated, pots, buying, stopped }: Props) {
    const found: string[] = [];
    if (stopped) {
        found.push(
            'The practice pots hit their floor, so they sell everything and stay in cash until it has been reviewed.',
        );
    }
    if (stale && updated) {
        const last = when(updated, { day: 'numeric', month: 'long', hour: '2-digit', minute: '2-digit' });
        found.push(`These figures are out of date. They were last updated on ${last}.`);
    }
    if (pots.length && !buying && !stopped) {
        found.push('Buying is paused. Bitcoin already held will still be sold when the rule says so.');
    }
    for (const pot of pots.filter((pot) => pot.locked)) {
        found.push(`The ${pot.size}% pot reached its drop limit. It won't buy again until it has been reviewed.`);
    }
    return found;
}

function reason({ account, live, signal, rules, ...practice }: Props) {
    const { buying, stopped } = live ?? practice;
    if (account && !live && !practice.pots.length) {
        return account.checked
            ? `Checked at ${when(account.checked, { hour: '2-digit', minute: '2-digit' })}.`
            : 'It will appear here within a minute or two.';
    }
    if (!signal) {
        if (live) {
            return "Bitcoin's price will appear here within five minutes.";
        }
        return buying
            ? 'The pots will appear here within five minutes.'
            : 'Practice is optional. To go straight to real money, run live:start in the Coolify terminal.';
    }
    const gap = Math.abs((signal.close / signal.average - 1) * 100).toFixed(0);
    const finished = `Bitcoin finished ${marketDay(signal.day)} ${gap}% ${signal.rising ? 'above' : 'below'} its ${rules.averageDays}-day average.`;
    if (stopped) {
        return finished;
    }
    if (signal.rising) {
        return `${finished} While it stays above, ${live ? 'the fund holds' : 'the pots hold'} some.`;
    }
    return buying ? `${finished} The ${live ? 'fund' : 'pots'} will buy after a day that finishes above it.` : finished;
}

export default function Home(props: Props) {
    usePoll(60_000);
    const [draft, setDraft] = useState<Draft | null>(null);
    const [view, setView] = useState<View>('market');
    const { name, canChange, account, live, buying, stopped, floor, updated, signal, market, pots, trades } = props;
    const mine = account?.checked ? account : null;
    const real = live !== null || account !== null;
    const [sky, hello] = greeting();
    const started = live !== null || pots.length > 0 || buying;
    const start = canChange && !started && (
        <button className="button" onClick={() => setBuying(true)}>
            <Icon shape="play" />
            Start the practice run
        </button>
    );

    return (
        <div className="page" style={palette(props.colours)}>
            <div className="workspace">
                <header className="top">
                    <Brand />
                    <span className={real ? 'money real' : 'money'}>
                        <Icon shape={real ? 'real' : 'practice'} />
                        {real ? 'Real money' : 'Practice money'}
                    </span>
                    {mine && <Switch view={view} onSwitch={setView} />}
                    <Link className="plain roomy" href="/whats-new">
                        <Icon shape="news" />
                        What&apos;s new
                    </Link>
                    <Link className="plain" href="/settings/trading">
                        <Icon shape="settings" />
                        Settings
                    </Link>
                    <button className="plain" onClick={() => router.post('/logout')}>
                        <Icon shape="signOut" />
                        Sign out
                    </button>
                </header>
                <AutomaticProblems automatic={props.automatic} canChange={canChange} />
                {[...accountProblems(account), ...liveProblems(live), ...problems(props)].map((problem) => (
                    <Problem key={problem} alert={false}>
                        {problem}
                    </Problem>
                ))}
                <div className="sheet">
                    <div className="intro">
                        <p className="hello">
                            <Icon shape={sky} />
                            {hello}, {name.split(' ')[0]}.
                        </p>
                        <h1>{headline(props)}</h1>
                        <p className="why">{reason(props)}</p>
                        {!account && start}
                        <Link className={props.automatic.on ? 'plain automatic' : 'plain'} href="/settings/trading">
                            <Icon shape="auto" />
                            Automatic trading is {props.automatic.halted ? 'halted' : props.automatic.on ? 'on' : 'off'}
                        </Link>
                    </div>
                    {/* Hidden rather than removed, so the chart stays where the person left it. */}
                    <div className="view" hidden={mine !== null && view !== 'market'}>
                        <Desk
                            watch={props.watch}
                            briefings={props.briefings}
                            account={account}
                            canChange={canChange}
                            onAsk={(text) => setDraft({ text })}
                        />
                    </div>
                    {mine && (
                        <div className="view" hidden={view !== 'account'}>
                            <Account account={mine} />
                        </div>
                    )}
                </div>
            </div>

            <main className="sheet">
                {signal && <Sea market={market} signal={signal} averageDays={props.rules.averageDays} />}
                {live && <LiveFund live={live} canChange={canChange} inAccount={account !== null} />}
                {props.desk && <OwnTrades desk={props.desk} />}
                {pots.length > 0 && (
                    <section className="pots practice">
                        <header className="panel">
                            {(real || props.desk) && (
                                <h2>
                                    <Icon shape="pot" />
                                    Practice pots
                                </h2>
                            )}
                            <p>
                                The pots sell everything if together they fall to <b>{pounds(floor)}</b>.
                            </p>
                        </header>
                        {pots.map((pot) => (
                            <PotCard key={pot.size} pot={pot} />
                        ))}
                        <div className="panel">
                            <h2>
                                <Icon shape="history" />
                                What has happened
                            </h2>
                            <Story trades={trades} practice />
                        </div>
                    </section>
                )}
                {account && !started ? (
                    <details className="panel rule">
                        <Summary icon="auto">The {props.rules.averageDays}-day rule (not running)</Summary>
                        <p>Optional. You can try it with practice money.</p>
                        {start}
                        <Decides {...props} />
                    </details>
                ) : (
                    <Decides {...props} />
                )}
            </main>

            <footer>
                <p>
                    <Link href="/whats-new">
                        <Icon shape="news" />
                        What&apos;s new in Breakwater
                    </Link>
                </p>
                <p>
                    {!real && 'No real money is being used. '}Prices come from Kraken
                    {pots.length > 0 && ', and each practice trade includes an estimated fee'}.
                    {updated && ` Last updated at ${when(updated, { hour: '2-digit', minute: '2-digit' })}.`}
                </p>
                <p>Breakwater is independent. Kraken doesn&apos;t make, run or endorse it.</p>
                <p>
                    TradingView Lightweight Charts™ Copyright (c) 2025{' '}
                    <a href="https://www.tradingview.com/" target="_blank" rel="noreferrer">
                        TradingView, Inc.
                    </a>
                </p>
                {canChange && pots.length > 0 && !stopped && (
                    <button className="plain" onClick={() => setBuying(!buying)}>
                        <Icon shape={buying ? 'pause' : 'play'} />
                        {`${buying ? 'Pause' : 'Resume'} ${live ? 'practice ' : ''}buying`}
                    </button>
                )}
            </footer>
            <Ask canChange={canChange} draft={draft} />
        </div>
    );
}

type View = 'market' | 'account';

const views: { view: View; name: string; icon: Shape }[] = [
    { view: 'market', name: 'The market', icon: 'chart' },
    { view: 'account', name: 'Your account', icon: 'real' },
];

function Switch({ view, onSwitch }: { view: View; onSwitch: (view: View) => void }) {
    return (
        <div className="tabs" role="group" aria-label="What to show">
            {views.map((one) => (
                <button key={one.view} aria-pressed={one.view === view} onClick={() => onSwitch(one.view)}>
                    <Icon shape={one.icon} />
                    {one.name}
                </button>
            ))}
        </div>
    );
}

function setBuying(on: boolean) {
    router.put('/buying', { on }, { preserveScroll: true });
}

// The average is drawn as the water's surface.
function Sea({ market, signal, averageDays }: { market: Day[]; signal: Day; averageDays: number }) {
    const all = market.flatMap((day) => [day.close, day.average]);
    const room = (Math.max(...all) - Math.min(...all)) * 0.12 || 1;
    const low = Math.min(...all) - room;
    const high = Math.max(...all) + room;
    const y = (price: number) => (300 * (high - price)) / (high - low);
    const line = (key: 'close' | 'average') =>
        market.map((day, i) => `${((i * 960) / (market.length - 1)).toFixed(1)},${y(day[key]).toFixed(1)}`).join(' L');

    return (
        <figure className="panel sea">
            <div className="waves">
                <svg
                    viewBox="0 0 1000 300"
                    preserveAspectRatio="none"
                    role="img"
                    aria-label={`Bitcoin's price over the last ${market.length} days. It is now ${dollars(signal.close)} and its ${averageDays}-day average is ${dollars(signal.average)}.`}
                >
                    <path d={`M${line('average')} H1000 V300 H0 Z`} className="water" />
                    <path d={`M${line('average')} H1000`} className="surface" />
                    <path d={`M${line('close')}`} className="price" />
                </svg>
                <span className="buoy" style={{ top: `${(y(signal.close) / 300) * 100}%` }} />
            </div>
            <figcaption>
                <span>
                    <i className="dot price-dot" />
                    Bitcoin&apos;s price <b>{dollars(signal.close)}</b>
                </span>
                <span>
                    <i className="dot water-dot" />
                    {averageDays}-day average <b>{dollars(signal.average)}</b>
                </span>
                <span className="note">Last {market.length} days, in US dollars</span>
            </figcaption>
        </figure>
    );
}

function Decides({ rules, signal, live, pots, floor, canChange }: Props) {
    const [changing, setChanging] = useState(false);
    const { averageDays, checkMinutes, maxLoss, feePercent, practiceSlipPercent, real } = rules;
    const average = `its ${averageDays}-day average`;

    if (changing) {
        return <ChangeSettings rules={rules} live={live !== null} done={() => setChanging(false)} />;
    }

    return (
        <section className="panel decides">
            <header>
                <h2>
                    <Icon shape="decide" />
                    How it decides
                </h2>
                {canChange && (
                    <button className="quiet" onClick={() => setChanging(true)}>
                        <Icon shape="change" />
                        Change settings
                    </button>
                )}
            </header>
            {(averageDays !== 50 || real.size !== 25 || maxLoss !== 22) && (
                <p className="note">
                    These settings haven&apos;t been tested on past prices. The tested ones were a 50-day average, 25%
                    for each buy and a 22% loss limit.
                </p>
            )}
            <dl>
                <Setting icon="buy" name="Buys when">
                    Bitcoin finishes a day above {average}
                </Setting>
                <Setting icon="sell" name="Sells when">
                    Bitcoin finishes a day at or below {average}
                </Setting>
                {signal && (
                    <Setting icon="chart" name="Last finish and average">
                        {dollars(signal.close)} against {dollars(signal.average)}
                    </Setting>
                )}
                <Setting icon="bitcoin" name="Price it follows">
                    Bitcoin in US dollars on Kraken, at midnight UTC
                </Setting>
                <Setting icon="clock" name="How often it checks">
                    Every {checkMinutes} minutes
                </Setting>
            </dl>

            <div>
                <h3>
                    <Icon shape="real" />
                    Real money limits
                </h3>
                <dl>
                    <Setting icon="limit" name="Most real money allowed">
                        {real.limit === null ? "Not set, so it can't buy" : pounds(real.limit)}
                    </Setting>
                    <Setting icon="share" name="Size of each buy">
                        Up to {real.size}% of the fund
                    </Setting>
                    <Setting icon="shield" name="Sells everything if the fund loses">
                        {maxLoss}%{live && `, at ${pounds(live.floor)}`}
                    </Setting>
                    <Setting icon="up" name="Furthest above the price it will buy">
                        {real.buySlipPercent}%
                    </Setting>
                    <Setting icon="down" name="Furthest below the price it will sell">
                        {real.sellSlipPercent}%
                    </Setting>
                    <Setting icon="repeat" name="Most tries at buying">
                        {real.buysPerDay} a day
                    </Setting>
                </dl>
            </div>

            {pots.length > 0 && (
                <div>
                    <h3>
                        <Icon shape="practice" />
                        Practice limits
                    </h3>
                    <dl>
                        {pots.map((pot) => (
                            <Setting key={pot.size} icon="pot" name={`${pot.size}% pot`}>
                                Stops buying after a {pot.maxDrop}% drop from its highest value
                            </Setting>
                        ))}
                        <Setting icon="shield" name="Sells everything if the pots lose">
                            {maxLoss}%, at {pounds(floor)}
                        </Setting>
                        <Setting icon="receipt" name="Fee added to each trade">
                            {feePercent}%
                        </Setting>
                        <Setting icon="falling" name="Worse price added to each trade">
                            {practiceSlipPercent}%
                        </Setting>
                    </dl>
                </div>
            )}
        </section>
    );
}

function Setting({ icon, name, children }: { icon: Shape; name: string; children: ReactNode }) {
    return (
        <div>
            <dt>
                <Icon shape={icon} />
                {name}
            </dt>
            <dd>{children}</dd>
        </div>
    );
}

function LiveFund({ live, canChange, inAccount }: { live: Live; canChange: boolean; inAccount: boolean }) {
    const [asking, setAsking] = useState(false);

    return (
        <section className="pair">
            <div className="panel">
                <h2>
                    <Icon shape={inAccount ? 'auto' : 'real'} />
                    {inAccount ? 'Run by the rule' : 'Real money'}
                </h2>
                {inAccount && <p className="note">This is part of your Kraken account, not on top of it.</p>}
                <p className="value">{pounds(live.value)}</p>
                <Change now={live.value} start={live.start} since={live.since} />
                <Split bitcoin={live.bitcoin} cash={live.cash} value={live.value} />
                <p>
                    It sells everything if it falls to <b>{pounds(live.floor)}</b>.
                </p>
                {canChange && !live.stopped && !asking && (
                    <button className="button stop" onClick={() => setAsking(true)}>
                        <Icon shape="stop" />
                        Stop and sell
                    </button>
                )}
                {canChange && !live.stopped && asking && (
                    <div role="alert">
                        <p>
                            <b>Sell all the real Bitcoin now and stop trading?</b>
                        </p>
                        <div className="actions">
                            <button
                                className="button stop"
                                onClick={() => router.post('/live/stop', {}, { onFinish: () => setAsking(false) })}
                            >
                                <Icon shape="yes" />
                                Yes, sell it now
                            </button>
                            <button className="plain" onClick={() => setAsking(false)}>
                                <Icon shape="no" />
                                No, keep going
                            </button>
                        </div>
                    </div>
                )}
            </div>
            <div className="panel">
                <h2>
                    <Icon shape="receipt" />
                    Real trades
                </h2>
                <Story trades={live.trades} />
            </div>
        </section>
    );
}

function OwnTrades({ desk }: { desk: Practice }) {
    return (
        <section className="pair practice">
            <div className="panel">
                <h2>
                    <Icon shape="practice" />
                    Your practice account
                </h2>
                <p className="note">Only trades you ask for. The rule never touches it.</p>
                <p className="value">{pounds(desk.value)}</p>
                <Change now={desk.value} start={desk.start} since={desk.since} />
                <Split bitcoin={desk.bitcoin} cash={desk.cash} value={desk.value} />
            </div>
            <div className="panel">
                <h2>
                    <Icon shape="talk" />
                    Trades you asked for
                </h2>
                <Story trades={desk.trades} />
            </div>
        </section>
    );
}

function Change({ now, start, since }: { now: number; start: number; since: number }) {
    const change = Math.round((now - start) * 100) / 100;

    return (
        <p className={change > 0 ? 'rose' : change < 0 ? 'fell' : undefined}>
            {change !== 0 && <Icon shape={change > 0 ? 'rising' : 'falling'} />}
            {change === 0
                ? 'Level with where it started'
                : `${change > 0 ? 'Up' : 'Down'} ${pounds(Math.abs(change))} since ${date(since)}`}
        </p>
    );
}

function Split({
    bitcoin,
    cash,
    value,
    children,
}: {
    bitcoin: number;
    cash: number;
    value: number;
    children?: ReactNode;
}) {
    return (
        <>
            <div className="split" aria-hidden="true">
                <span style={{ width: `${(100 * bitcoin) / value}%` }} />
            </div>
            <dl>
                <div>
                    <dt>
                        <i className="dot price-dot" />
                        In Bitcoin
                    </dt>
                    <dd>{pounds(bitcoin)}</dd>
                </div>
                <div>
                    <dt>
                        <i className="dot cash-dot" />
                        In cash
                    </dt>
                    <dd>{pounds(cash)}</dd>
                </div>
                {children}
            </dl>
        </>
    );
}

function PotCard({ pot }: { pot: Pot }) {
    return (
        <article className="panel">
            <h2>
                <Icon shape="pot" />
                {pot.size}% pot
            </h2>
            <p className="note">Puts {pot.size}% of its money into Bitcoin each time it buys.</p>
            <p className="value">{pounds(pot.value)}</p>
            <Change now={pot.value} start={pot.start} since={pot.since} />
            <Split bitcoin={pot.bitcoin} cash={pot.cash} value={pot.value}>
                <div>
                    <dt>
                        <Icon shape="stop" />
                        Stops buying if it falls to
                    </dt>
                    <dd>{pounds(pot.lockAt)}</dd>
                </div>
            </Split>
        </article>
    );
}

function Story({ trades, practice = false }: { trades: Trade[]; practice?: boolean }) {
    if (!trades.length) {
        return <p>No trades yet. Sitting in cash is part of the plan, and some waits are long.</p>;
    }
    return (
        <ol className="story">
            {trades.map((trade) => (
                <li key={trade.id}>
                    <time>
                        <Icon shape={trade.side === 'Buy' ? 'buy' : 'sell'} />
                        {date(trade.time)}
                    </time>
                    <span>
                        {`${trade.side === 'Buy' ? 'Bought' : 'Sold'} ${pounds(trade.amount)} of Bitcoin${practice ? ` in the ${trade.size}% pot` : ''}. The fee was ${pounds(trade.fee)}.`}
                    </span>
                </li>
            ))}
        </ol>
    );
}
