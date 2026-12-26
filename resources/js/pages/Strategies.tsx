import { Link, router, useHttp } from '@inertiajs/react';
import { useState } from 'react';

import { useAction } from '../action';
import type { Colours } from '../colours';
import { explain } from '../components/Ask';
import Icon from '../components/Icon';
import { gain, money, type Past } from '../components/PastPrices';
import Problem, { Hitch } from '../components/Problem';
import SettingsPage from '../components/SettingsPage';
import Summary from '../components/Summary';
import Warnings from '../components/Warnings';
import { when } from '../format';
import { describe, twin, withSignals, type Finding, type Rules, type Strategy } from '../trading';

export interface Props {
    colours: Colours | null;
    canChange: boolean;
    strategies: Strategy[];
    /** The one automatic trading follows. */
    using: number | null;
    rules: Rules;
    /** What to know about each strategy, by its id. */
    findings: Record<number, Finding[]>;
    /** How far a price must rise to cover the fees, such as "1.6%". */
    breakEven: string;
    /** When the riskier part of a change to that one starts. */
    waiting: number | null;
}

export default function Strategies(props: Props) {
    const { colours, canChange, strategies, using, rules, waiting, findings, breakEven } = props;
    const http = useHttp<Record<string, never>, { id: number; past: Past | null }[]>({});
    const [compared, setCompared] = useState<{ key: string; past: Map<number, Past | null> } | null>(null);
    const [problem, setProblem] = useState<string | null>(null);
    const key = JSON.stringify([strategies.map(({ id, signals }) => [id, signals]), rules]);
    // Results for strategies that have changed since would be wrong.
    const past = compared?.key === key ? compared.past : null;

    const compare = () => {
        const fail = (why: string) => {
            setProblem(why);
            return false;
        };
        setProblem(null);
        // Every failure is already shown by the callbacks.
        http.post('/settings/strategies/comparison', {
            onSuccess: (all: { id: number; past: Past | null }[]) =>
                setCompared({ key, past: new Map(all.map((one) => [one.id, one.past])) }),
            onHttpException: (response: { status: number; data: string }) =>
                fail(explain(response.status, response.data)),
            onNetworkError: () => fail("The website can't be reached."),
        }).catch(() => {});
    };

    return (
        <SettingsPage colours={colours} current="/settings/strategies">
            <section className="bare notice comparison">
                <p>A strategy says when to buy and sell. Your coins and amounts stay on the Trading page.</p>
                <Warnings findings={[]} breakEven={breakEven} />
                {canChange && (
                    <div className="actions">
                        <button className="quiet" disabled={http.processing} onClick={compare}>
                            <Icon shape="history" />
                            {http.processing ? 'Trying them all…' : 'Compare on past prices'}
                        </button>
                    </div>
                )}
                {problem && <Hitch role="alert">{problem}</Hitch>}
                {past && <Compared past={past} biggestBuy={rules.biggest_buy} />}
            </section>
            {strategies.map((one) => (
                <One
                    key={one.id}
                    strategy={one}
                    canChange={canChange}
                    using={one.id === using}
                    waiting={waiting}
                    past={past?.get(one.id)}
                    findings={findings[one.id]}
                    same={twin(withSignals(rules, one.signals), strategies, one.id)}
                />
            ))}
        </SettingsPage>
    );
}

export function Compared({ past, biggestBuy }: { past: Map<number, Past | null>; biggestBuy: number }) {
    const known = [...past.values()].find((one) => one !== null);
    if (!known) {
        return <p>There aren&apos;t enough past prices for your coins yet.</p>;
    }
    const months = Math.round((known.to - known.from) / 86_400 / 30.4);

    return (
        <>
            <p>
                Over the last {months} months, buying once and keeping it: <b>{gain(known.kept)}</b>, down{' '}
                {money(known.kept_worst_fall)} at worst. Each strategy&apos;s result is below.
            </p>
            <p className="note">
                A rough guide, from one price a day and £{biggestBuy} a buy. The one that did best here may only have
                been lucky.
            </p>
        </>
    );
}

export function One({
    strategy,
    canChange,
    using,
    waiting,
    past,
    findings = [],
    same,
}: {
    strategy: Strategy;
    canChange: boolean;
    using: boolean;
    waiting: number | null;
    /** Undefined until they are compared. */
    past?: Past | null;
    findings?: Finding[];
    /** Another strategy that is exactly like it. */
    same?: string;
}) {
    const { busy, problem, options } = useAction();
    const [name, setName] = useState(strategy.name);
    const { buys, sells, average } = describe(strategy);
    const url = `/settings/strategies/${strategy.id}`;

    return (
        <section className="panel strategy" aria-labelledby={`strategy-${strategy.id}`}>
            <header className="actions">
                <h2 id={`strategy-${strategy.id}`}>
                    <Icon shape="decide" />
                    {strategy.name}
                </h2>
                {using && (
                    <p>
                        <Icon shape="auto" />
                        Used by automatic trading
                        {waiting !== null &&
                            `. Its riskier changes start ${when(waiting, { weekday: 'long', hour: '2-digit', minute: '2-digit' })}`}
                    </p>
                )}
            </header>
            {past && (
                <p>
                    <b className={past.made < 0 ? 'fell' : 'rose'}>{gain(past.made)}</b>, down {money(past.worst_fall)}{' '}
                    at worst. {past.trades} finished {past.trades === 1 ? 'trade' : 'trades'}, {past.good} with a gain.
                    {past.stopped !== null && ' It reached your loss limit and stopped buying.'}
                </p>
            )}
            <div className="terms-of">
                <Terms title="Buys when all agree" terms={buys} />
                <Terms title="Sells for any one" terms={sells} />
                <Terms title="The average" terms={average} />
            </div>
            <Warnings findings={findings} same={same} />
            {problem && <Problem>{problem}</Problem>}
            {canChange && (
                <div className="actions">
                    <Link className="quiet" href={`/settings/trading?strategy=${strategy.id}`}>
                        <Icon shape="choose" />
                        {using ? 'Change it' : 'Use or change it'}
                    </Link>
                    <button className="plain" disabled={busy} onClick={() => router.post(`${url}/copy`, {}, options)}>
                        <Icon shape="copy" />
                        Copy
                    </button>
                    <details className="drop">
                        <Summary icon="change">Rename</Summary>
                        <form
                            onSubmit={(event) => {
                                event.preventDefault();
                                router.put(url, { name }, options);
                            }}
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
                            <button className="button" disabled={busy || name.trim() === strategy.name}>
                                <Icon shape="save" />
                                Save name
                            </button>
                        </form>
                    </details>
                    {!using && (
                        <details className="drop">
                            <Summary icon="remove">Delete</Summary>
                            <div>
                                <p>This can&apos;t be undone.</p>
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
                    )}
                </div>
            )}
        </section>
    );
}

function Terms({ title, terms }: { title: string; terms: string[] }) {
    return (
        <div>
            <h3>{title}</h3>
            <ul>
                {terms.map((term) => (
                    <li key={term}>{term}</li>
                ))}
            </ul>
        </div>
    );
}
