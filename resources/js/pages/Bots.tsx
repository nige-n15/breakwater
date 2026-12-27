import { Link, router } from '@inertiajs/react';
import { useState, type ReactNode } from 'react';

import { useAction } from '../action';
import { coinTone, type Colours } from '../colours';
import { Coin } from '../components/Account';
import CheckKraken from '../components/CheckKraken';
import CodeInput from '../components/CodeInput';
import Icon from '../components/Icon';
import Problem, { Hitch } from '../components/Problem';
import { ProtectionCheck, useProtection } from '../components/Protection';
import SettingsPage from '../components/SettingsPage';
import Summary from '../components/Summary';
import VerdictOnPast, { type Verdict } from '../components/Verdict';
import { date, pounds, when } from '../format';
import {
    draftOf,
    follows,
    limits,
    rulesOf,
    tradingPage,
    withSignals,
    type Choice,
    type Draft,
    type Rules,
    type Strategy,
} from '../trading';
import { Coins, Level, Stop } from './Trading';

export interface Bot {
    id: number;
    name: string;
    strategy: string;
    strategyId: number;
    buying: boolean;
    lostOut: boolean;
    problem: string | null;
    start: number;
    value: number;
    since: number;
    checked: number | null;
    coins: Choice[];
    /** Names of the coins it has now. */
    holding: string[];
    test: Verdict;
    /** Whether its strategy has changed since the test. */
    changed: boolean;
    trades: {
        id: number;
        time: number;
        side: string;
        coin: string;
        name: string;
        amount: string;
        why: string;
    }[];
}

/** A bot that trades real money. Its settings are on the Trading page. */
export interface LiveBot {
    id: number;
    name: string;
    on: boolean;
    lostOut: boolean;
    strategy: string | null;
    coins: Choice[];
    holding: string[];
    /** Pounds made or lost on closed trades. Null until it is first switched on. */
    made: number | null;
}

/** What they share. */
export interface Together {
    /** Whole pounds they may lose between them. Null while there is only one. */
    maxLoss: number | null;
    /** A higher limit that starts later. */
    waiting: { maxLoss: number; at: number } | null;
    lostOut: boolean;
    halted: string | null;
}

export interface Props {
    colours: Colours | null;
    canChange: boolean;
    hasTwoFactor: boolean;
    bots: Bot[];
    real: LiveBot[];
    together: Together;
    /** How many there can be. */
    mostReal: number;
    coins: Choice[];
    /** Coins that live bots trade already. No two can share one. */
    taken: string[];
    strategies: Strategy[];
    rules: Rules;
}

export default function Bots(props: Props) {
    const { colours, canChange, bots, real, together } = props;

    return (
        <SettingsPage colours={colours} current="/settings/bots">
            {together.halted && (
                <CheckKraken canChange={canChange}>
                    <p>
                        {together.halted}. No live bot buys or sells until you have looked at your orders on Kraken,
                        except by a stop-loss already waiting there.
                    </p>
                </CheckKraken>
            )}
            {(real.length > 1 || together.maxLoss !== null) && <All {...props} />}
            {real.map((bot) => (
                <Live key={bot.id} bot={bot} halted={together.halted !== null} canChange={canChange} />
            ))}
            {bots.map((bot) => (
                <One key={bot.id} bot={bot} canChange={canChange} />
            ))}
            {canChange && <Create key={`${bots.length} ${real.length}`} {...props} />}
        </SettingsPage>
    );
}

/** What every live bot shares, and the one place that stops them all. */
export function All({
    real,
    together,
    canChange,
    hasTwoFactor,
}: Pick<Props, 'real' | 'together' | 'canChange' | 'hasTwoFactor'>) {
    const { busy, errors, options } = useAction();
    const [pounds, setPounds] = useState(String(together.maxLoss ?? ''));
    const [code, setCode] = useState('');
    const on = real.filter((bot) => bot.on).length;
    const higher = Number(pounds) > (together.waiting?.maxLoss ?? together.maxLoss ?? 0);

    return (
        <section className="panel strategy" aria-labelledby="all">
            <header className="actions">
                <h2 id="all">
                    <Icon shape="shield" />
                    All your live bots
                </h2>
                <p>
                    <b>{on === 0 ? 'None are on' : on === 1 ? '1 is on' : `${on} are on`}</b>
                </p>
            </header>
            {together.lostOut && (
                <Problem alert={false}>
                    Together they reached this loss limit, so none of them buy. Switching one on again starts the count
                    afresh.
                </Problem>
            )}
            {together.maxLoss !== null && (
                <p>
                    If they lose <b>£{together.maxLoss}</b> between them, they all stop buying.
                    {together.waiting &&
                        ` That becomes £${together.waiting.maxLoss} ${when(together.waiting.at, { weekday: 'long', hour: '2-digit', minute: '2-digit' })}.`}
                </p>
            )}
            {canChange && (
                <div className="actions">
                    <Stop buying={on > 0} holding={real.some((bot) => bot.holding.length > 0)} />
                    {together.maxLoss !== null && (
                        <details className="drop">
                            <Summary icon="limit">Change the limit</Summary>
                            <form
                                onSubmit={(event) => {
                                    event.preventDefault();
                                    router.put(
                                        '/settings/live-limit',
                                        { max_loss: Number(pounds), code: code || null },
                                        options,
                                    );
                                    setCode('');
                                }}
                            >
                                <label>
                                    Most they may lose together, in pounds
                                    <input
                                        type="number"
                                        required
                                        min={1}
                                        max={10_000}
                                        value={pounds}
                                        onChange={(event) => setPounds(event.target.value)}
                                    />
                                </label>
                                {Object.values(errors).map((why) => (
                                    <Problem key={why}>Not saved. {why}</Problem>
                                ))}
                                {higher &&
                                    (hasTwoFactor ? (
                                        <>
                                            <p>A higher limit needs a code and starts in 24 hours.</p>
                                            <CodeInput
                                                label="The 6 digits in your authenticator app"
                                                value={code}
                                                onChange={setCode}
                                            />
                                        </>
                                    ) : (
                                        <p>A higher limit needs two-step sign-in. Set that up first.</p>
                                    ))}
                                <button className="button" disabled={busy || (higher && !hasTwoFactor)}>
                                    <Icon shape="save" />
                                    Save limit
                                </button>
                            </form>
                        </details>
                    )}
                </div>
            )}
        </section>
    );
}

export function Live({ bot, halted, canChange }: { bot: LiveBot; halted: boolean; canChange: boolean }) {
    const { busy, problem, options } = useAction();
    const { id, name, on, lostOut, strategy, coins, holding, made } = bot;

    return (
        <section className="panel strategy" aria-labelledby={`live-${id}`}>
            <header className="actions">
                <h2 id={`live-${id}`}>
                    <Icon shape="robot" />
                    {name}
                </h2>
                <p>
                    <Icon shape="real" />
                    Real money. <b>{halted ? 'Halted' : on ? 'On' : 'Off'}</b>
                </p>
            </header>
            {lostOut && <Problem alert={false}>It reached its own loss limit, so it stopped buying.</Problem>}
            {made !== null && made !== 0 && (
                <p>
                    <b className={made > 0 ? 'rose' : 'fell'}>
                        {made > 0 ? 'Made' : 'Lost'} {pounds(Math.abs(made))}
                    </b>{' '}
                    on finished trades, after fees.
                </p>
            )}
            <p>
                {holding.length > 0 && `Holding ${holding.join(', ')}. `}
                {strategy ? `Follows ${strategy}` : 'Has settings of its own'}, trading{' '}
                {coins.map(({ name }) => name).join(', ')}.
            </p>
            {problem && <Problem>{problem}</Problem>}
            <div className="actions">
                <Link className="quiet" href={tradingPage(id)}>
                    <Icon shape="settings" />
                    {canChange ? (on ? 'Look at it or change it' : 'Change it or switch it on') : 'Look at it'}
                </Link>
                {canChange && id !== 1 && !on && holding.length === 0 && (
                    <details className="drop">
                        <Summary icon="remove">Delete</Summary>
                        <div>
                            <p>Its past trades still count towards your loss limit. This can&apos;t be undone.</p>
                            <button
                                className="button stop"
                                disabled={busy}
                                onClick={() => router.delete(`/settings/live-bots/${id}`, options)}
                            >
                                <Icon shape="remove" />
                                Delete it
                            </button>
                        </div>
                    </details>
                )}
            </div>
        </section>
    );
}

export function One({ bot, canChange }: { bot: Bot; canChange: boolean }) {
    const { busy, problem, options } = useAction();
    const url = `/settings/bots/${bot.id}`;
    const change = Math.round((bot.value - bot.start) * 100) / 100;

    return (
        <section className="panel strategy practice-bot" aria-labelledby={`bot-${bot.id}`}>
            <header className="actions">
                <h2 id={`bot-${bot.id}`}>
                    <Icon shape="robot" />
                    {bot.name}
                </h2>
                <p>
                    <Icon shape="practice" />
                    Practice money
                </p>
            </header>
            {bot.lostOut && <Problem alert={false}>It reached its loss limit, so it stopped buying.</Problem>}
            {bot.problem && <Problem alert={false}>The last check didn&apos;t finish. {bot.problem}</Problem>}
            <p>
                <b>{pounds(bot.value)}</b>{' '}
                <span className={change > 0 ? 'rose' : change < 0 ? 'fell' : undefined}>
                    {change === 0
                        ? 'Level with where it started'
                        : `${change > 0 ? 'Up' : 'Down'} ${pounds(Math.abs(change))} since ${date(bot.since)}`}
                </span>
            </p>
            <p>
                {bot.holding.length > 0 ? `Holding ${bot.holding.join(', ')}. ` : 'All in cash. '}
                {!bot.buying && !bot.lostOut && 'Paused, so it only sells. '}
                Follows {bot.strategy}, trading {bot.coins.map(({ name }) => name).join(', ')}.
            </p>
            {bot.test.answer === 'lost_money' && <Hitch>{bot.test.summary}</Hitch>}
            {bot.changed && <p className="note">Its strategy has changed since the test below.</p>}
            <div className="actions">
                <details className="drop">
                    <Summary icon="history">Its test on past prices</Summary>
                    <div>
                        <VerdictOnPast verdict={bot.test} />
                    </div>
                </details>
                {bot.trades.length > 0 && (
                    <details className="drop">
                        <Summary icon="receipt">What it has done</Summary>
                        <ul className="cards">
                            {bot.trades.map(({ id, time, side, coin, name, amount, why }) => (
                                <li key={id} style={coinTone(coin)}>
                                    <p className="what">
                                        <Coin code={coin} />
                                        {side === 'buy' ? 'Bought' : 'Sold'} {amount} of {name}
                                    </p>
                                    <p className="note">
                                        {date(time)}, {when(time, { hour: '2-digit', minute: '2-digit' })}. {why}
                                    </p>
                                </li>
                            ))}
                        </ul>
                    </details>
                )}
                {canChange && (
                    <>
                        {!bot.lostOut && (
                            <button
                                className="plain"
                                disabled={busy}
                                onClick={() => router.put(url, { buying: !bot.buying }, options)}
                            >
                                <Icon shape={bot.buying ? 'pause' : 'play'} />
                                {bot.buying ? 'Pause' : 'Resume'}
                            </button>
                        )}
                        <Link className="plain" href={`/settings/trading?strategy=${bot.strategyId}`}>
                            <Icon shape="real" />
                            Use this strategy with real money
                        </Link>
                        <details className="drop">
                            <Summary icon="remove">Delete</Summary>
                            <div>
                                <p>Its trades go too. This can&apos;t be undone.</p>
                                <button
                                    className="button stop"
                                    disabled={busy}
                                    onClick={() => router.delete(url, options)}
                                >
                                    <Icon shape="remove" />
                                    Delete it
                                </button>
                            </div>
                        </details>
                    </>
                )}
            </div>
            {problem && <Problem>{problem}</Problem>}
        </section>
    );
}

export function Create({ strategies, coins, rules, real, taken, together, mostReal }: Props) {
    const { busy, errors, options } = useAction();
    const [simulated, setSimulated] = useState(true);
    const [name, setName] = useState('');
    const [strategy, setStrategy] = useState(strategies[0]?.id);
    const [money, setMoney] = useState('200');
    const [draft, setDraft] = useState<Draft>(() => draftOf(rules));
    const chosen = strategies.find(({ id }) => id === strategy);
    const typed = rulesOf(draft);
    const field = { draft, setDraft, errors, changes: [] };
    const free = coins.filter(({ code }) => !taken.includes(code));
    const all = typed && chosen ? { ...withSignals(typed, chosen.signals) } : null;
    const protection = useProtection(simulated ? all : null);
    // Stop-losses and take-profits belong to a strategy, so better ones become a new strategy. The first is untouched.
    const use = (better: Rules) => {
        setDraft(draftOf(better));
        if (!chosen || follows(better, chosen)) {
            return;
        }
        const taken = strategies.map(({ name }) => name);
        const base = `${chosen.name.slice(0, 25)}, protected`;
        let title = base;
        for (let number = 2; taken.includes(title); number++) {
            title = `${base} ${number}`;
        }
        router.post(
            '/settings/strategies',
            { name: title, rules: { ...better } },
            {
                ...options,
                preserveState: true,
                onSuccess: (page) => {
                    const made = (page.props.strategies as Strategy[]).find(({ name }) => name === title);
                    if (made) {
                        setStrategy(made.id);
                    }
                },
            },
        );
    };
    const [refused, setRefused] = useState<string | null>(null);
    const asking = JSON.stringify([strategy, money, all]);
    // The warning is about exactly these choices. Any other has to be tried first.
    const lost = refused === asking;

    return (
        <form
            className="panel new-bot"
            aria-labelledby="new-bot"
            onSubmit={(event) => {
                event.preventDefault();
                if (!simulated) {
                    if (typed) {
                        router.post('/settings/live-bots', { name, strategy, rules: { ...typed } }, options);
                    }
                } else if (all && !protection.checked) {
                    protection.ask();
                } else if (all) {
                    router.post(
                        '/settings/bots',
                        { name, strategy, pounds: Number(money), rules: all, anyway: lost },
                        {
                            ...options,
                            onError: (errors) => {
                                options.onError(errors);
                                setRefused(errors.lost ? asking : null);
                            },
                        },
                    );
                }
            }}
        >
            <h2 id="new-bot">
                <Icon shape="robot" />
                New bot
            </h2>
            <fieldset className="choices">
                <legend>What it trades with</legend>
                <label>
                    <input type="radio" name="mode" checked={simulated} onChange={() => setSimulated(true)} />
                    Practice money
                </label>
                <label>
                    <input
                        type="radio"
                        name="mode"
                        checked={!simulated}
                        onChange={() => {
                            setSimulated(false);
                            setDraft({ ...draft, coins: draft.coins.filter((code) => !taken.includes(code)) });
                        }}
                    />
                    Real money
                </label>
            </fieldset>
            <label>
                Strategy
                <select value={strategy} onChange={(event) => setStrategy(Number(event.target.value))}>
                    {strategies.map(({ id, name }) => (
                        <option key={id} value={id}>
                            {name}
                        </option>
                    ))}
                </select>
            </label>
            {simulated ? (
                <>
                    <label>
                        Its name
                        <input
                            type="text"
                            required
                            maxLength={40}
                            value={name}
                            onChange={(event) => setName(event.target.value)}
                        />
                    </label>
                    <label>
                        Practice pounds to start with
                        <input
                            type="number"
                            required
                            min={10}
                            max={100_000}
                            value={money}
                            onChange={(event) => setMoney(event.target.value)}
                        />
                    </label>
                    <div className="group">
                        <Coins {...field} coins={coins} />
                        {limits.map((one) => (
                            <Level key={one.key} field={one} {...field} />
                        ))}
                    </div>
                    {all && (
                        <ProtectionCheck
                            seen={protection}
                            rules={all}
                            coins={coins}
                            onFill={use}
                            fill="Save as a new strategy and use it"
                            canAsk={false}
                        />
                    )}
                    {Object.entries(errors).map(([key, why]) => (
                        <Problem key={key}>Not started. {why}</Problem>
                    ))}
                    <p>It is tried on past prices first, and you are told if it would have lost money.</p>
                    <button className="button" disabled={busy || protection.asking || !all}>
                        <Icon shape="play" />
                        {protection.asking
                            ? 'The assistant is checking…'
                            : !protection.checked
                              ? 'Check protection'
                              : busy
                                ? 'Trying it on past prices…'
                                : lost
                                  ? 'Start it anyway'
                                  : 'Test it, then start'}
                    </button>
                </>
            ) : (
                <Real
                    room={real.length < mostReal}
                    most={mostReal}
                    free={free.length > 0}
                    busy={busy}
                    ready={typed !== null}
                    limit={together.maxLoss ?? rules.max_loss}
                >
                    <label>
                        Its name
                        <input
                            type="text"
                            required
                            maxLength={40}
                            value={name}
                            onChange={(event) => setName(event.target.value)}
                        />
                    </label>
                    <div className="group">
                        <Coins {...field} coins={free} />
                        {limits.map((one) => (
                            <Level key={one.key} field={one} {...field} />
                        ))}
                    </div>
                    {Object.entries(errors).map(([key, why]) => (
                        <Problem key={key}>Not added. {why}</Problem>
                    ))}
                </Real>
            )}
        </form>
    );
}

/** The part of the form for a bot that will trade real money. It is added switched off. */
function Real({
    room,
    most,
    free,
    busy,
    ready,
    limit,
    children,
}: {
    room: boolean;
    most: number;
    /** Whether any coin is left for it. */
    free: boolean;
    busy: boolean;
    ready: boolean;
    limit: number;
    children: ReactNode;
}) {
    if (!room) {
        return <p>You can have {most} live bots. Delete one to make room for another.</p>;
    }
    if (!free) {
        return (
            <p>
                Your live bots already trade every coin you watch, and no two can share one. Watch another coin on the
                front page first.
            </p>
        );
    }

    return (
        <>
            {children}
            <p>
                It is added switched off. You switch it on from its own page, with a code from your phone. If all your
                live bots lose £{limit} between them, they all stop buying.
            </p>
            <button className="button" disabled={busy || !ready}>
                <Icon shape="real" />
                {busy ? 'Adding…' : 'Add it, switched off'}
            </button>
        </>
    );
}
