import { router, usePoll } from '@inertiajs/react';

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

export interface Props {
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

const pounds = (amount: number) => amount.toLocaleString('en-GB', { style: 'currency', currency: 'GBP' });
const dollars = (amount: number) => '$' + amount.toLocaleString('en-GB', { maximumFractionDigits: 0 });
const when = (time: number, options: Intl.DateTimeFormatOptions) =>
    new Date(time * 1000).toLocaleString('en-GB', { timeZone: 'Europe/London', ...options });
const date = (time: number) => when(time, { day: 'numeric', month: 'long' });
// Kraken's days are UTC days, so name them in UTC.
const marketDay = (time: number) => when(time, { day: 'numeric', month: 'long', timeZone: 'UTC' });

function greeting() {
    const hour = new Date().getHours();
    return hour < 12 ? 'Good morning' : hour < 18 ? 'Good afternoon' : 'Good evening';
}

function headline({ pots, buying }: Props) {
    if (!pots.length) {
        return buying ? 'The practice run is about to start.' : "The practice run hasn't started yet.";
    }
    return pots.some((pot) => pot.bitcoin > 0) ? "You're holding some Bitcoin." : 'Your money is waiting in cash.';
}

function problems({ stale, updated, pots, buying, stopped }: Props) {
    const found: string[] = [];
    if (stopped) {
        found.push('The fund hit its floor, so the pots sell everything and stay in cash until it has been reviewed.');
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

function reason({ signal, buying, stopped }: Props) {
    if (!signal) {
        return buying
            ? 'The pots will appear here within five minutes.'
            : 'Once it starts, this page will show what each pot is worth and why it bought or sold.';
    }
    const gap = Math.abs((signal.close / signal.average - 1) * 100).toFixed(0);
    const finished = `Bitcoin finished ${marketDay(signal.day)} ${gap}%`;
    if (stopped) {
        return `${finished} ${signal.rising ? 'above' : 'below'} its 50-day average.`;
    }
    return signal.rising
        ? `${finished} above its 50-day average. While it stays above, the pots hold some.`
        : `${finished} below its 50-day average.${buying ? ' The pots will buy after a day that finishes above it.' : ''}`;
}

export default function Home(props: Props) {
    usePoll(60_000);
    const { name, canChange, buying, stopped, floor, updated, signal, market, pots, trades } = props;

    return (
        <div className="page">
            <div className="sky">
                <header className="wrap top">
                    <b className="brand">Breakwater</b>
                    <span className="practice">Practice money</span>
                    <button className="plain" onClick={() => router.post('/logout')}>
                        Sign out
                    </button>
                </header>
                <div className="wrap intro">
                    <p className="hello">
                        {greeting()}, {name.split(' ')[0]}.
                    </p>
                    <h1>{headline(props)}</h1>
                    {problems(props).map((problem) => (
                        <p key={problem} className="problem">
                            {problem}
                        </p>
                    ))}
                    <p className="why">{reason(props)}</p>
                    {canChange && !pots.length && !buying && (
                        <button className="button" onClick={() => setBuying(true)}>
                            Start the practice run
                        </button>
                    )}
                </div>
            </div>

            <main>
                {signal && <Sea market={market} signal={signal} />}
                {pots.length > 0 && (
                    <>
                        <div className="wrap pots">
                            {pots.map((pot) => (
                                <PotCard key={pot.size} pot={pot} />
                            ))}
                        </div>
                        <p className="wrap">
                            The pots sell everything if together they fall to <b>{pounds(floor)}</b>.
                        </p>
                        <div className="wrap story">
                            <h2>What has happened</h2>
                            <Story trades={trades} />
                        </div>
                    </>
                )}
            </main>

            <footer className="wrap">
                <p>
                    No real money is being used. Prices come from Kraken, and each trade includes an estimated fee.
                    {updated && ` Last updated at ${when(updated, { hour: '2-digit', minute: '2-digit' })}.`}
                </p>
                {canChange && pots.length > 0 && !stopped && (
                    <button className="plain" onClick={() => setBuying(!buying)}>
                        {buying ? 'Pause buying' : 'Resume buying'}
                    </button>
                )}
            </footer>
        </div>
    );
}

function setBuying(on: boolean) {
    router.put('/buying', { on }, { preserveScroll: true });
}

// The 50-day average is drawn as the water's surface.
function Sea({ market, signal }: { market: Day[]; signal: Day }) {
    const all = market.flatMap((day) => [day.close, day.average]);
    const room = (Math.max(...all) - Math.min(...all)) * 0.12 || 1;
    const low = Math.min(...all) - room;
    const high = Math.max(...all) + room;
    const y = (price: number) => (300 * (high - price)) / (high - low);
    const line = (key: 'close' | 'average') =>
        market.map((day, i) => `${((i * 960) / (market.length - 1)).toFixed(1)},${y(day[key]).toFixed(1)}`).join(' L');

    return (
        <figure className="sea">
            <div className="chart">
                <svg
                    viewBox="0 0 1000 300"
                    preserveAspectRatio="none"
                    role="img"
                    aria-label={`Bitcoin's price over the last ${market.length} days. It is now ${dollars(signal.close)} and its 50-day average is ${dollars(signal.average)}.`}
                >
                    <path d={`M${line('average')} H1000 V300 H0 Z`} className="water" />
                    <path d={`M${line('average')} H1000`} className="surface" />
                    <path d={`M${line('close')}`} className="halo" />
                    <path d={`M${line('close')}`} className="price" />
                </svg>
                <span className="buoy" style={{ top: `${(y(signal.close) / 300) * 100}%` }} />
            </div>
            <figcaption className="wrap">
                <span>
                    <i className="key price-key" />
                    Bitcoin&apos;s price <b>{dollars(signal.close)}</b>
                </span>
                <span>
                    <i className="key water-key" />
                    50-day average <b>{dollars(signal.average)}</b>
                </span>
                <span className="span">Last {market.length} days, in US dollars</span>
            </figcaption>
        </figure>
    );
}

function PotCard({ pot }: { pot: Pot }) {
    const change = Math.round((pot.value - pot.start) * 100) / 100;
    const direction = change > 0 ? 'up' : change < 0 ? 'down' : '';

    return (
        <article>
            <h2>{pot.size}% pot</h2>
            <p className="note">Puts {pot.size}% of its money into Bitcoin each time it buys.</p>
            <p className="value">{pounds(pot.value)}</p>
            <p className={`change ${direction}`}>
                {change === 0
                    ? 'Level with where it started'
                    : `${change > 0 ? 'Up' : 'Down'} ${pounds(Math.abs(change))} since ${date(pot.since)}`}
            </p>
            <div className="split" aria-hidden="true">
                <span style={{ width: `${(100 * pot.bitcoin) / pot.value}%` }} />
            </div>
            <dl>
                <div>
                    <dt>
                        <i className="key price-key" />
                        In Bitcoin
                    </dt>
                    <dd>{pounds(pot.bitcoin)}</dd>
                </div>
                <div>
                    <dt>
                        <i className="key cash-key" />
                        In cash
                    </dt>
                    <dd>{pounds(pot.cash)}</dd>
                </div>
                <div>
                    <dt>Stops buying if it falls to</dt>
                    <dd>{pounds(pot.lockAt)}</dd>
                </div>
            </dl>
        </article>
    );
}

function Story({ trades }: { trades: Trade[] }) {
    if (!trades.length) {
        return <p>No trades yet. Sitting in cash is part of the plan, and some waits are long.</p>;
    }
    return (
        <ol>
            {trades.map((trade) => (
                <li key={trade.id}>
                    <time>{date(trade.time)}</time>
                    <span>
                        {`${trade.side === 'Buy' ? 'Bought' : 'Sold'} ${pounds(trade.amount)} of Bitcoin in the ${trade.size}% pot. The fee was ${pounds(trade.fee)}.`}
                    </span>
                </li>
            ))}
        </ol>
    );
}
