import { Link, router } from '@inertiajs/react';
import { useState } from 'react';

import { useAction } from '../action';
import { coinTone, type Colours } from '../colours';
import { Coin } from '../components/Account';
import Icon from '../components/Icon';
import { Result, type Past } from '../components/PastPrices';
import Problem from '../components/Problem';
import { ProtectionCheck, useProtection } from '../components/Protection';
import SettingsPage from '../components/SettingsPage';
import Summary from '../components/Summary';
import { date, pounds, when } from '../format';
import {
    draftOf,
    follows,
    limits,
    rulesOf,
    withSignals,
    type Choice,
    type Draft,
    type Rules,
    type Strategy,
} from '../trading';
import { Coins, Level } from './Trading';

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
    test: Past;
    /** What it lost in the test, if it did. */
    lost: string | null;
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

export interface Props {
    colours: Colours | null;
    canChange: boolean;
    bots: Bot[];
    /** The bot that trades real money, set up on the Trading page. */
    real: { on: boolean; halted: boolean; strategy: string | null };
    coins: Choice[];
    strategies: Strategy[];
    rules: Rules;
}

export default function Bots(props: Props) {
    const { colours, canChange, bots, real } = props;

    return (
        <SettingsPage colours={colours} current="/settings/bots">
            <section className="panel strategy" aria-labelledby="real">
                <header className="actions">
                    <h2 id="real">
                        <Icon shape="real" />
                        Real money
                    </h2>
                    <p>
                        <b>{real.halted ? 'Halted' : real.on ? 'On' : 'Off'}</b>
                        {real.strategy && `, using ${real.strategy}`}
                    </p>
                </header>
                <div className="actions">
                    <Link className="quiet" href="/settings/trading">
                        <Icon shape="settings" />
                        {canChange ? 'Look at it or change it' : 'Look at it'}
                    </Link>
                </div>
            </section>
            {bots.map((bot) => (
                <One key={bot.id} bot={bot} canChange={canChange} />
            ))}
            {canChange && <Create key={bots.length} {...props} />}
        </SettingsPage>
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
            {bot.lost && <Problem alert={false}>This lost {bot.lost} on past prices.</Problem>}
            {bot.changed && <p className="note">Its strategy has changed since the test below.</p>}
            <div className="actions">
                <details className="drop">
                    <Summary icon="history">Its test on past prices</Summary>
                    <div>
                        <Result past={bot.test} rules={null} />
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

export function Create({ strategies, coins, rules }: Props) {
    const { busy, errors, options } = useAction();
    const [simulated, setSimulated] = useState(true);
    const [name, setName] = useState('');
    const [strategy, setStrategy] = useState(strategies[0]?.id);
    const [money, setMoney] = useState('200');
    const [draft, setDraft] = useState<Draft>(() => draftOf(rules));
    const chosen = strategies.find(({ id }) => id === strategy);
    const typed = rulesOf(draft);
    const field = { draft, setDraft, errors, changes: [] };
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
                if (all && !protection.checked) {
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
                    <input type="radio" name="mode" checked={!simulated} onChange={() => setSimulated(false)} />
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
                <>
                    <p>There is one real-money bot. It needs a code from your phone and has limits of its own.</p>
                    <Link className="button" href={`/settings/trading?strategy=${strategy}`}>
                        <Icon shape="real" />
                        Set up real money
                    </Link>
                </>
            )}
        </form>
    );
}
