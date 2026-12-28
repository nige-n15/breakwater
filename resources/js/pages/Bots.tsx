import { Link, router } from '@inertiajs/react';
import { useEffect, useRef, useState, type ReactNode } from 'react';

import { useAction } from '../action';
import type { Colours } from '../colours';
import CheckKraken from '../components/CheckKraken';
import CodeInput from '../components/CodeInput';
import Facts, { type Fact } from '../components/Facts';
import Icon from '../components/Icon';
import Problem, { Hitch } from '../components/Problem';
import { ProtectionCheck, useProtection } from '../components/Protection';
import SettingsPage from '../components/SettingsPage';
import Summary from '../components/Summary';
import Trades, { type Trade } from '../components/Trades';
import Triggers from '../components/Triggers';
import VerdictOnPast, { type Verdict } from '../components/Verdict';
import { date, pounds, when } from '../format';
import {
    draftOf,
    follows,
    rulesOf,
    tradingPage,
    withSignals,
    type Choice,
    type Draft,
    type Rules,
    type Strategy,
} from '../trading';
import { Limits, Stop } from './Trading';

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
    /** What it follows now. */
    rules: Rules;
    trades: Trade[];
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
    /** The settings in force now. */
    rules: Rules;
    trades: Trade[];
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
    /** The currency with the most free cash, if that is known. */
    mostCash: string | null;
    /** Coins that live bots trade already. No two can share one. */
    taken: string[];
    strategies: Strategy[];
    rules: Rules;
}

export default function Bots(props: Props) {
    const { colours, canChange, bots, real, together } = props;
    const [adding, setAdding] = useState(false);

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
            <section className="panel" aria-labelledby="bots">
                <header className="actions bots-bar">
                    <h2 id="bots">
                        <Icon shape="robot" />
                        Your bots
                    </h2>
                    {canChange && (
                        <button type="button" className="button" onClick={() => setAdding(true)}>
                            <Icon shape="add" />
                            New bot
                        </button>
                    )}
                </header>
                <div className="bot-list">
                    {real.map((bot) => (
                        <Live key={bot.id} bot={bot} halted={together.halted !== null} canChange={canChange} />
                    ))}
                    {bots.map((bot) => (
                        <One key={bot.id} bot={bot} canChange={canChange} />
                    ))}
                </div>
            </section>
            {canChange && adding && <NewBot {...props} onClose={() => setAdding(false)} />}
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

/** One bot, folded to its name, its money and its strategy. Trouble shows without opening it. */
function Card({
    name,
    real,
    strategy,
    trouble,
    rules,
    trades,
    facts,
    children,
}: {
    name: string;
    real: boolean;
    strategy: string;
    /** A word or two, such as "Halted". */
    trouble: string | null;
    rules: Rules;
    trades: Trade[];
    facts: Fact[];
    children: ReactNode;
}) {
    return (
        <details className={real ? 'bot' : 'bot practice-bot'}>
            <summary>
                <Icon shape="robot" />
                <h3>{name}</h3>
                <span className={real ? 'money real' : 'money'}>
                    <Icon shape={real ? 'real' : 'practice'} />
                    {real ? 'Real' : 'Practice'}
                </span>
                <span className="follows">
                    <Icon shape="decide" />
                    {strategy}
                </span>
                {trouble && (
                    <span className="trouble">
                        <Icon shape="warning" />
                        {trouble}
                    </span>
                )}
                <Icon shape="open" />
            </summary>
            <div className="inside">
                <Facts facts={facts} />
                <Triggers signals={rules} />
                <section>
                    <h3>
                        <Icon shape="limit" />
                        Its limits
                    </h3>
                    <Facts
                        facts={[
                            { icon: 'buy', name: 'Each order', value: `£${rules.biggest_buy}` },
                            { icon: 'clock', name: 'In 24 hours', value: `£${rules.most_a_day}` },
                            { icon: 'shield', name: 'Loss limit', value: `£${rules.max_loss}` },
                            { icon: 'pounds', name: 'Kept as cash', value: `${100 - rules.most_in_coins}%` },
                            { icon: 'share', name: 'In one coin', value: `${rules.most_in_one}%` },
                        ]}
                    />
                </section>
                <section>
                    <h3>
                        <Icon shape="history" />
                        Its trades
                    </h3>
                    {trades.length > 0 ? <Trades trades={trades} /> : <p className="note">None yet.</p>}
                </section>
                {children}
            </div>
        </details>
    );
}

const names = (coins: Choice[]) => coins.map(({ name }) => name).join(', ') || 'None';

export function Live({ bot, halted, canChange }: { bot: LiveBot; halted: boolean; canChange: boolean }) {
    const { busy, problem, options } = useAction();
    const { id, name, on, lostOut, strategy, coins, holding, made, rules, trades } = bot;

    return (
        <Card
            name={name}
            real
            strategy={strategy ?? 'Its own settings'}
            trouble={halted ? 'Halted' : lostOut ? 'Reached its loss limit' : null}
            rules={rules}
            trades={trades}
            facts={[
                { icon: 'off', name: 'Now', value: halted ? 'Halted' : on ? 'On' : 'Off' },
                ...(made === null
                    ? []
                    : [
                          {
                              icon: made < 0 ? ('falling' as const) : ('rising' as const),
                              name: made < 0 ? 'Lost, after fees' : 'Made, after fees',
                              value: (
                                  <span className={made > 0 ? 'rose' : made < 0 ? 'fell' : undefined}>
                                      {pounds(Math.abs(made))}
                                  </span>
                              ),
                          },
                      ]),
                { icon: 'coins', name: 'Coins', value: names(coins) },
                { icon: 'pot', name: 'Holding', value: holding.join(', ') || 'Nothing' },
            ]}
        >
            {lostOut && <Problem alert={false}>It reached its own loss limit, so it stopped buying.</Problem>}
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
        </Card>
    );
}

export function One({ bot, canChange }: { bot: Bot; canChange: boolean }) {
    const { busy, problem, options } = useAction();
    const url = `/settings/bots/${bot.id}`;
    const change = Math.round((bot.value - bot.start) * 100) / 100;

    return (
        <Card
            name={bot.name}
            real={false}
            strategy={bot.strategy}
            trouble={bot.lostOut ? 'Reached its loss limit' : bot.problem ? "Last check didn't finish" : null}
            rules={bot.rules}
            trades={bot.trades}
            facts={[
                {
                    icon: 'off',
                    name: 'Now',
                    value: bot.lostOut ? 'Stopped buying' : bot.buying ? 'On' : 'Paused, only sells',
                },
                { icon: 'practice', name: 'Worth', value: pounds(bot.value) },
                {
                    icon: change < 0 ? 'falling' : 'rising',
                    name: `Since ${date(bot.since)}`,
                    value:
                        change === 0 ? (
                            'Level'
                        ) : (
                            <span className={change > 0 ? 'rose' : 'fell'}>
                                {change > 0 ? 'Up' : 'Down'} {pounds(Math.abs(change))}
                            </span>
                        ),
                },
                { icon: 'coins', name: 'Coins', value: names(bot.coins) },
                { icon: 'pot', name: 'Holding', value: bot.holding.join(', ') || 'Nothing' },
            ]}
        >
            {bot.lostOut && <Problem alert={false}>It reached its loss limit, so it stopped buying.</Problem>}
            {bot.problem && <Problem alert={false}>The last check didn&apos;t finish. {bot.problem}</Problem>}
            {bot.test.answer === 'lost_money' && <Hitch>{bot.test.summary}</Hitch>}
            {bot.changed && <p className="note">Its strategy has changed since its test on past prices.</p>}
            <div className="actions">
                <details className="drop">
                    <Summary icon="history">Its test on past prices</Summary>
                    <div>
                        <VerdictOnPast verdict={bot.test} />
                    </div>
                </details>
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
        </Card>
    );
}

/** The form in a window of its own. It starts empty each time, and Escape closes it. */
function NewBot({ onClose, ...props }: Props & { onClose: () => void }) {
    const dialog = useRef<HTMLDialogElement>(null);
    useEffect(() => dialog.current?.showModal(), []);

    return (
        <dialog ref={dialog} className="window" aria-labelledby="new-bot" onClose={onClose}>
            <header className="actions">
                <h2 id="new-bot">
                    <Icon shape="robot" />
                    New bot
                </h2>
                <button type="button" className="plain" onClick={() => dialog.current?.close()}>
                    <Icon shape="no" />
                    Close
                </button>
            </header>
            <Create {...props} onAdded={() => dialog.current?.close()} />
        </dialog>
    );
}

export function Create({
    strategies,
    coins,
    rules,
    real,
    taken,
    together,
    mostReal,
    mostCash,
    onAdded,
}: Props & { onAdded: () => void }) {
    const { busy, errors, options } = useAction();
    const [simulated, setSimulated] = useState(true);
    const [name, setName] = useState('');
    const [strategy, setStrategy] = useState(strategies[0]?.id);
    const [money, setMoney] = useState('200');
    const [draft, setDraft] = useState<Draft>(() => draftOf(mostCash ? { ...rules, currency: mostCash } : rules));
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
            className="new-bot"
            aria-labelledby="new-bot"
            onSubmit={(event) => {
                event.preventDefault();
                if (!simulated) {
                    if (typed) {
                        router.post(
                            '/settings/live-bots',
                            { name, strategy, rules: { ...typed } },
                            { ...options, onSuccess: onAdded },
                        );
                    }
                } else if (all && !protection.checked) {
                    protection.ask();
                } else if (all) {
                    router.post(
                        '/settings/bots',
                        { name, strategy, pounds: Number(money), rules: all, anyway: lost },
                        {
                            ...options,
                            onSuccess: onAdded,
                            onError: (errors) => {
                                options.onError(errors);
                                setRefused(errors.lost ? asking : null);
                            },
                        },
                    );
                }
            }}
        >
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
                        <Limits {...field} coins={coins} mostCash={mostCash} loss={chosen?.signals.stop_loss ?? null} />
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
                    <p className="note">It is tried on past prices before it starts.</p>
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
                        <Limits {...field} coins={free} mostCash={mostCash} loss={chosen?.signals.stop_loss ?? null} />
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
