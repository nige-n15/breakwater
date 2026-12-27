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
import Picture from '../components/Picture';
import Problem from '../components/Problem';
import { date, pounds, when } from '../format';

interface Day {
    day: number;
    close: number;
    average: number;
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

interface Bot {
    id: number;
    name: string;
    start: number;
    value: number;
    since: number;
}

export interface Rules {
    averageDays: number;
    checkMinutes: number;
    maxLoss: number;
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
    signal: (Day & { rising: boolean }) | null;
    market: Day[];
    /** They trade practice money. */
    bots: Bot[];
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

function headline({ account, live, bots }: Props) {
    if (account) {
        return account.checked ? `You have ${pounds(account.total)} on Kraken.` : 'Reading your Kraken account.';
    }
    if (live) {
        return live.bitcoin > 0 ? "You're holding some Bitcoin." : 'Your money is waiting in cash.';
    }
    if (!bots.length) {
        return 'Nothing is running yet.';
    }
    return bots.length === 1 ? 'Your practice bot is running.' : `You have ${bots.length} practice bots.`;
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

function reason({ account, live, signal, rules }: Props) {
    if (!live) {
        if (!account) {
            return 'A practice bot tries a strategy with pretend money.';
        }
        return account.checked
            ? `Checked at ${when(account.checked, { hour: '2-digit', minute: '2-digit' })}.`
            : 'It will appear here within a minute or two.';
    }
    if (!signal) {
        return "Bitcoin's price will appear here within five minutes.";
    }
    const gap = Math.abs((signal.close / signal.average - 1) * 100).toFixed(0);
    const finished = `Bitcoin finished ${marketDay(signal.day)} ${gap}% ${signal.rising ? 'above' : 'below'} its ${rules.averageDays}-day average.`;
    if (live.stopped) {
        return finished;
    }
    if (signal.rising) {
        return `${finished} While it stays above, the fund holds some.`;
    }
    return live.buying ? `${finished} The fund will buy after a day that finishes above it.` : finished;
}

export default function Home(props: Props) {
    usePoll(60_000);
    const [draft, setDraft] = useState<Draft | null>(null);
    const [view, setView] = useState<View>('market');
    const { name, canChange, account, live, signal, market, bots } = props;
    const mine = account?.checked ? account : null;
    const real = live !== null || account !== null;
    const [sky, hello] = greeting();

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
                {[...accountProblems(account), ...liveProblems(live)].map((problem) => (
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
                        <Link className="plain" href="/settings/bots">
                            <Icon shape="robot" />
                            Bots
                        </Link>
                        <Link
                            className={props.automatic.on ? 'plain automatic' : 'plain'}
                            href={props.automatic.count > 1 ? '/settings/bots' : '/settings/trading'}
                        >
                            <Icon shape="auto" />
                            {props.automatic.count > 1 && !props.automatic.halted
                                ? `${props.automatic.count} live bots are on`
                                : `Automatic trading is ${props.automatic.halted ? 'halted' : props.automatic.on ? 'on' : 'off'}`}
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
                {bots.length > 0 && <PracticeBots bots={bots} />}
                {live && signal && <Sea market={market} signal={signal} averageDays={props.rules.averageDays} />}
                {live && <LiveFund live={live} canChange={canChange} inAccount={account !== null} />}
                {props.desk && <OwnTrades desk={props.desk} />}
                {live && <Decides {...props} />}
            </main>

            <footer>
                <p>
                    <Link href="/whats-new">
                        <Icon shape="news" />
                        What&apos;s new in Breakwater
                    </Link>
                </p>
                <p>{!real && 'No real money is being used. '}Prices come from Kraken.</p>
                <p>Breakwater is independent. Kraken doesn&apos;t make, run or endorse it.</p>
                <p>
                    TradingView Lightweight Charts™ Copyright (c) 2025{' '}
                    <a href="https://www.tradingview.com/" target="_blank" rel="noreferrer">
                        TradingView, Inc.
                    </a>
                </p>
            </footer>
            <Ask canChange={canChange} draft={draft}>
                {props.watch.canPaint && <Picture />}
            </Ask>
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

function Decides({ rules, signal, live, canChange }: Props) {
    const [changing, setChanging] = useState(false);
    const { averageDays, checkMinutes, maxLoss, real } = rules;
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

function PracticeBots({ bots }: { bots: Bot[] }) {
    return (
        <section className="panel practice-bot">
            <h2>
                <Icon shape="robot" />
                Practice bots
            </h2>
            <dl>
                {bots.map((bot) => (
                    <div key={bot.id}>
                        <dt>{bot.name}</dt>
                        <dd>
                            <b>{pounds(bot.value)}</b>
                            <Change now={bot.value} start={bot.start} since={bot.since} />
                        </dd>
                    </div>
                ))}
            </dl>
            <Link className="plain" href="/settings/bots">
                See what they are doing
            </Link>
        </section>
    );
}

function Story({ trades }: { trades: Trade[] }) {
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
                        {`${trade.side === 'Buy' ? 'Bought' : 'Sold'} ${pounds(trade.amount)} of Bitcoin. The fee was ${pounds(trade.fee)}.`}
                    </span>
                </li>
            ))}
        </ol>
    );
}
