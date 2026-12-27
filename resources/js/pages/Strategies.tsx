import { Link, router, useHttp } from '@inertiajs/react';
import { useState } from 'react';

import { useAction } from '../action';
import type { Colours } from '../colours';
import { explain } from '../components/Ask';
import Icon from '../components/Icon';
import { gain, money, type Past } from '../components/PastPrices';
import { useOutlook } from '../components/NextCheck';
import Problem, { Hitch } from '../components/Problem';
import SettingsPage from '../components/SettingsPage';
import Summary from '../components/Summary';
import Warnings from '../components/Warnings';
import { when } from '../format';
import {
    average,
    buying,
    describe,
    differences,
    draftOf,
    rulesOf,
    selling,
    tradingPage,
    twin,
    withSignals,
    type Draft,
    type Finding,
    type Rules,
    type Strategy,
} from '../trading';
import { Group, HowMany, Level, needingNow, Toggle } from './Trading';

export interface Props {
    colours: Colours | null;
    canChange: boolean;
    strategies: Strategy[];
    /** The live bots that follow each strategy, by its id. */
    using: Record<number, Following[]>;
    /** Names of the practice bots that follow each strategy, by its id. */
    bots: Record<number, string[]>;
    /** How many strategies can be kept. */
    most: number;
    rules: Rules;
    /** What to know about each strategy, by its id. */
    findings: Record<number, Finding[]>;
    /** How far a price must rise to cover the fees, such as "1.6%". */
    breakEven: string;
}

/** A live bot that follows a strategy. */
export interface Following {
    id: number;
    name: string;
    /** When the riskier part of a change to it starts. */
    waiting: number | null;
}

export default function Strategies(props: Props) {
    const { colours, canChange, strategies, using, bots, most, rules, findings, breakEven } = props;
    // One form at a time, so nothing half-typed is ever out of sight.
    const [opened, setEditing] = useState<number | 'new' | null>(null);
    const free = strategies.some(({ id }) => id === opened && !using[id]);
    const editing = opened === 'new' || free ? opened : null;
    const [added, setAdded] = useState<string | null>(null);
    const close = () => setEditing(null);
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
                        {strategies.length < most && editing !== 'new' && (
                            <button
                                className="button"
                                disabled={editing !== null}
                                onClick={() => {
                                    setAdded(null);
                                    setEditing('new');
                                }}
                            >
                                <Icon shape="decide" />
                                New strategy
                            </button>
                        )}
                        <button className="quiet" disabled={http.processing} onClick={compare}>
                            <Icon shape="history" />
                            {http.processing ? 'Trying them all…' : 'Compare on past prices'}
                        </button>
                    </div>
                )}
                {canChange && strategies.length >= most && (
                    <p className="note">You can keep {most} strategies. Delete one to make room for another.</p>
                )}
                {typeof editing === 'number' && (
                    <p className="note">Save or cancel the one you are changing before you start another.</p>
                )}
                {added && <p role="status">“{added}” is saved. It is the last one on this page.</p>}
                {problem && <Hitch role="alert">{problem}</Hitch>}
                {past && <Compared past={past} biggestBuy={rules.biggest_buy} />}
            </section>
            {editing === 'new' && (
                <Editor
                    strategies={strategies}
                    rules={rules}
                    onSaved={(name) => {
                        setAdded(name);
                        close();
                    }}
                    onCancel={close}
                />
            )}
            {strategies.map((one) =>
                one.id === editing ? (
                    <Editor
                        key={one.id}
                        strategy={one}
                        bots={bots[one.id]}
                        strategies={strategies}
                        rules={rules}
                        onSaved={close}
                        onCancel={close}
                    />
                ) : (
                    <One
                        key={one.id}
                        strategy={one}
                        canChange={canChange}
                        using={using[one.id]}
                        past={past?.get(one.id)}
                        findings={findings[one.id]}
                        same={twin(withSignals(rules, one.signals), strategies, one.id)}
                        locked={editing !== null}
                        onChange={() => {
                            setAdded(null);
                            setEditing(one.id);
                        }}
                    />
                ),
            )}
        </SettingsPage>
    );
}

/** Makes a strategy, or changes one that no live bot uses. */
export function Editor({
    strategy,
    bots = [],
    strategies,
    rules,
    onSaved,
    onCancel,
}: {
    /** Left out for a new one. */
    strategy?: Strategy;
    /** The practice bots that follow it. */
    bots?: string[];
    strategies: Strategy[];
    /** What automatic trading uses. A new one starts from its signals, and its coins and amounts are never changed. */
    rules: Rules;
    onSaved: (name: string) => void;
    onCancel: () => void;
}) {
    const { busy, errors, options } = useAction();
    // Kept from when it was opened, so a later change to the page's settings doesn't look like one made here.
    const [before] = useState(() => (strategy ? withSignals(rules, strategy.signals) : rules));
    const [name, setName] = useState(strategy?.name ?? '');
    const [draft, setDraft] = useState<Draft>(() => draftOf(before));
    const typed = rulesOf(draft);
    const seen = useOutlook(typed ?? before, '');
    const changes = strategy && typed ? differences(before, typed, []) : [];
    const unsaved = !strategy || !typed || changes.length > 0 || name.trim() !== strategy.name;
    const field = { draft, setDraft, errors, changes };
    const title = strategy ? `Change “${strategy.name}”` : 'New strategy';

    const save = (rules: Rules) => {
        const done = { ...options, onSuccess: () => onSaved(name.trim()) };
        const form = { name, rules: { ...rules } };
        if (strategy) {
            router.put(`/settings/strategies/${strategy.id}`, form, done);
        } else {
            router.post('/settings/strategies', form, done);
        }
    };

    return (
        <form
            className="strategy-form"
            aria-label={title}
            onSubmit={(event) => {
                event.preventDefault();
                if (typed) {
                    save(typed);
                }
            }}
        >
            <section className="panel strategy">
                <h2>
                    <Icon shape="decide" />
                    {title}
                </h2>
                <label>
                    Its name
                    <input
                        type="text"
                        required
                        // The button that opened this has gone, so carry on from here.
                        autoFocus
                        maxLength={40}
                        disabled={busy}
                        value={name}
                        onChange={(event) => setName(event.target.value)}
                    />
                </label>
                {!strategy && <p className="note">It starts with the settings from your Trading page.</p>}
            </section>
            <fieldset className="levels" disabled={busy}>
                <Group icon="buy" title="Buy triggers" note={needingNow(draft, 'buy_needs')}>
                    <HowMany which="buy_needs" {...field} />
                    {buying.map((one) => (
                        <Level key={one.key} field={one} {...field} />
                    ))}
                    <div className="level">
                        <Toggle
                            label="The assistant can hold back a buy"
                            on={draft.second_look}
                            onChange={(second_look) => setDraft({ ...draft, second_look })}
                        />
                        <p className="note">It looks at each buy first. It can never start one.</p>
                    </div>
                </Group>
                <Group icon="sell" title="Sell triggers" note={needingNow(draft, 'sell_needs')}>
                    <HowMany which="sell_needs" {...field} />
                    {selling.map((one) => (
                        <Level key={one.key} field={one} {...field} />
                    ))}
                </Group>
                <Group icon="chart" title="The average" note="Used for buying and selling.">
                    <Level field={average} {...field} />
                </Group>
            </fieldset>
            <div className="panel save-bar">
                {Object.entries(errors).map(([key, why]) => (
                    <Problem key={key}>Not saved. {why}</Problem>
                ))}
                {typed && (
                    <Warnings
                        findings={seen.outlook?.findings ?? []}
                        same={twin(typed, strategies, strategy?.id ?? null)}
                    />
                )}
                {typed && seen.problem && !Object.values(errors).includes(seen.problem) && (
                    <Hitch role="status">{seen.problem}</Hitch>
                )}
                {bots.length > 0 && (
                    <p className="follows">
                        <Icon shape="robot" />
                        <span>
                            {bots.length === 1 ? 'A practice bot uses' : 'Practice bots use'} this strategy:{' '}
                            {bots.join(', ')}. {bots.length === 1 ? 'It follows' : 'They follow'} your changes from the
                            next check.
                        </span>
                    </p>
                )}
                <button className="button" disabled={busy || !unsaved}>
                    <Icon shape="save" />
                    {busy ? 'Saving…' : 'Save strategy'}
                </button>
                <button type="button" className="plain" disabled={busy} onClick={onCancel}>
                    <Icon shape="no" />
                    Cancel
                </button>
                <p className="note">This doesn&apos;t change automatic trading.</p>
            </div>
        </form>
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
    using = [],
    past,
    findings = [],
    same,
    locked = false,
    onChange,
}: {
    strategy: Strategy;
    canChange: boolean;
    /** The live bots that follow it. */
    using?: Following[];
    /** Undefined until they are compared. */
    past?: Past | null;
    findings?: Finding[];
    /** Another strategy that is exactly like it. */
    same?: string;
    /** Whether another one is being changed. */
    locked?: boolean;
    onChange?: () => void;
}) {
    const { busy, problem, options } = useAction();
    const [name, setName] = useState(strategy.name);
    const { buys, buysWhen, sells, sellsWhen, average } = describe(strategy);
    const url = `/settings/strategies/${strategy.id}`;
    const live = using.length > 0;
    const starts = using.flatMap(({ waiting }) => waiting ?? []);

    return (
        <section className="panel strategy" aria-labelledby={`strategy-${strategy.id}`}>
            <header className="actions">
                <h2 id={`strategy-${strategy.id}`}>
                    <Icon shape="decide" />
                    {strategy.name}
                </h2>
                {using.length > 0 && (
                    <p>
                        <Icon shape="auto" />
                        Used with real money by {using.map(({ name }) => name).join(', ')}
                        {starts.length > 0 &&
                            `. Its riskier changes start ${when(Math.min(...starts), { weekday: 'long', hour: '2-digit', minute: '2-digit' })}`}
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
                <Terms title={buysWhen} terms={buys} />
                <Terms title={sellsWhen} terms={sells} />
                <Terms title="The average" terms={average} />
            </div>
            <Warnings findings={findings} same={same} />
            {problem && <Problem>{problem}</Problem>}
            {canChange && live && (
                <p className="note">
                    Real money follows this one, so riskier changes need a code and wait a day. Only the Trading page
                    can do that.
                </p>
            )}
            {canChange && (
                <div className="actions">
                    {!live && (
                        <button className="quiet" disabled={locked || busy} onClick={onChange}>
                            <Icon shape="change" />
                            Change
                        </button>
                    )}
                    <Link className={live ? 'quiet' : 'plain'} href={tradingPage(using[0]?.id ?? 1, strategy.id)}>
                        <Icon shape="real" />
                        {live ? 'Change it on the Trading page' : 'Use it with real money'}
                    </Link>
                    <button className="plain" disabled={busy} onClick={() => router.post(`${url}/copy`, {}, options)}>
                        <Icon shape="copy" />
                        Copy
                    </button>
                    {live && (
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
                    )}
                    {!live && (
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
