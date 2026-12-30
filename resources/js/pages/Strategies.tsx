import { Link, router, useHttp } from '@inertiajs/react';
import { Fragment, useState } from 'react';

import { useAction } from '../action';
import type { Colours } from '../colours';
import { explain } from '../components/Ask';
import CodeInput from '../components/CodeInput';
import Icon from '../components/Icon';
import { SignalLevels } from '../components/Levels';
import LostBefore from '../components/LostBefore';
import { useOutlook, type Preview } from '../components/NextCheck';
import PastPrices, { gain, money, type Past } from '../components/PastPrices';
import Problem, { Hitch } from '../components/Problem';
import { ProtectionCheck, useProtection } from '../components/Protection';
import SettingsPage from '../components/SettingsPage';
import { Changes } from '../components/StartsLater';
import Summary from '../components/Summary';
import Triggers from '../components/Triggers';
import Warnings from '../components/Warnings';
import { when } from '../format';
import {
    differences,
    draftOf,
    rulesOf,
    botPage,
    twin,
    withSignals,
    workedOut,
    type Choice,
    type Draft,
    type Finding,
    type ReadyMade,
    type Rules,
    type Strategy,
} from '../trading';
import { useWarning } from '../warning';
import { NeedsPhone } from './LiveBot';

export interface Props {
    colours: Colours | null;
    canChange: boolean;
    hasTwoFactor: boolean;
    strategies: Strategy[];
    ready: ReadyMade;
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
    /** The settings last saved for it, with its own coins and amounts. */
    rules: Rules;
    coins: Choice[];
}

export default function Strategies(props: Props) {
    const { colours, canChange, strategies, ready, using, bots, most, rules, findings, breakEven } = props;
    // One form at a time, so nothing half-typed is ever out of sight.
    const [opened, setEditing] = useState<number | 'new' | null>(null);
    const there = strategies.some(({ id }) => id === opened);
    const editing = opened === 'new' || there ? opened : null;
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
                <p>A strategy says when to buy and sell. Coins and amounts belong to each bot, on the Trading page.</p>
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
                    ready={ready}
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
                        using={using[one.id]}
                        hasTwoFactor={props.hasTwoFactor}
                        strategies={strategies}
                        ready={ready}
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

/**
 * Makes a strategy, or changes one. Live bots that follow it change too, so riskier parts need a code and wait a day.
 */
export function Editor({
    strategy,
    bots = [],
    using = [],
    hasTwoFactor = false,
    strategies,
    ready,
    rules: usual,
    onSaved,
    onCancel,
}: {
    /** Left out for a new one. */
    strategy?: Strategy;
    /** The practice bots that follow it. */
    bots?: string[];
    /** The live bots that follow it. */
    using?: Following[];
    hasTwoFactor?: boolean;
    strategies: Strategy[];
    ready: ReadyMade;
    /** What automatic trading uses. A new one starts from its stop-loss, and its coins and amounts are never changed. */
    rules: Rules;
    onSaved: (name: string) => void;
    onCancel: () => void;
}) {
    const { busy, errors, options } = useAction();
    const [code, setCode] = useState('');
    const live = using.length > 0;
    // With real money, what one order could lose or make is worked out from that bot's own coins and amounts.
    const rules = using[0]?.rules ?? usual;
    // Kept from when it was opened, so a later change to the page's settings doesn't look like one made here.
    const [before] = useState(() => (strategy ? withSignals(rules, strategy.signals) : rules));
    const [name, setName] = useState(strategy?.name ?? '');
    const [draft, setDraft] = useState<Draft>(() =>
        strategy ? draftOf(before, ready) : workedOut(draftOf(before, ready), 'signals'),
    );
    const typed = rulesOf(draft);
    const seen = useOutlook<Preview>(
        typed ?? before,
        '',
        1,
        strategy ? `/settings/strategies/${strategy.id}/outlook` : undefined,
    );
    const changes = strategy && typed ? differences(before, typed, []) : [];
    const changed = changes.length > 0;
    const protection = useProtection(live ? typed : null);
    const warning = useWarning(JSON.stringify(typed));
    const needsCode = live && changed && ((seen.current && seen.outlook?.needsCode) || errors.code !== undefined);
    const unsaved = !strategy || !typed || changed || name.trim() !== strategy.name;
    const field = { draft, setDraft, errors, changes };
    const title = strategy ? `Change “${strategy.name}”` : 'New strategy';

    // A new one takes its style's name, unless someone has typed another.
    const suggest = (style: string) => {
        if (
            strategy ||
            (name.trim() !== '' && !ready.styles.some((one) => name.trim().replace(/ \d+$/, '') === one.name))
        ) {
            return;
        }
        let free = style;
        for (let number = 2; strategies.some((one) => one.name === free); number++) {
            free = `${style} ${number}`;
        }
        setName(free);
    };

    const save = (rules: Rules) => {
        const done = {
            ...options,
            onSuccess: () => onSaved(name.trim()),
            onError: (errors: Record<string, string>) => {
                options.onError(errors);
                warning.note(errors);
                if (errors.code) {
                    setCode('');
                }
            },
        };
        const form = { name, rules: { ...rules } };
        if (strategy) {
            router.put(
                `/settings/strategies/${strategy.id}`,
                { ...form, code: code || null, anyway: warning.agreed },
                done,
            );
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
                {!strategy && <p className="note">It starts with the stop-loss your first bot uses.</p>}
            </section>
            <fieldset className="levels" disabled={busy}>
                <SignalLevels styles={ready.styles} {...field} onStyle={suggest} />
            </fieldset>
            <section className="panel" aria-label="Past prices">
                <PastPrices rules={typed} bot={using[0]?.id ?? 1} />
            </section>
            <div className={live && unsaved ? 'panel save-bar changed' : 'panel save-bar'}>
                {Object.entries(errors)
                    .filter(([key]) => key !== 'lost')
                    .map(([key, why]) => (
                        <Problem key={key}>Not saved. {why}</Problem>
                    ))}
                <LostBefore warning={warning} not="Not saved yet" anyway="save it" />
                {live && (
                    <p className="follows">
                        <Icon shape="real" />
                        <span>
                            <b>
                                {using.map(({ name }) => `“${name}”`).join(', ')}{' '}
                                {using.length === 1 ? 'follows' : 'follow'} this strategy with real money, so{' '}
                                {using.length === 1 ? 'it changes' : 'they change'} too.
                            </b>
                        </span>
                    </p>
                )}
                {live && changed && <Changes changes={changes} />}
                {live && typed && (
                    <ProtectionCheck
                        seen={protection}
                        rules={typed}
                        coins={using[0].coins}
                        onFill={(rules) => setDraft(draftOf(rules, ready))}
                    />
                )}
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
                {needsCode &&
                    (hasTwoFactor ? (
                        <>
                            <p>This takes more risk, so that part needs a code and starts in 24 hours.</p>
                            <CodeInput label="The 6 digits in your authenticator app" value={code} onChange={setCode} />
                        </>
                    ) : (
                        <NeedsPhone>This takes more risk, so it needs two-step sign-in.</NeedsPhone>
                    ))}
                {live && changed && !needsCode && seen.current && seen.outlook?.delayed && (
                    <p>This takes more risk, so that part doesn&apos;t start straight away. It waits a day.</p>
                )}
                <button className="button" disabled={busy || !unsaved || (needsCode && !hasTwoFactor)}>
                    <Icon shape="save" />
                    {busy ? 'Saving…' : 'Save strategy'}
                </button>
                <button type="button" className="plain" disabled={busy} onClick={onCancel}>
                    <Icon shape="no" />
                    Cancel
                </button>
                {!live && <p className="note">This doesn&apos;t change automatic trading.</p>}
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
    const url = `/settings/strategies/${strategy.id}`;
    const live = using.length > 0;
    const starts = using.flatMap(({ waiting }) => waiting ?? []);

    return (
        <section className="panel strategy" aria-label={strategy.name}>
            <header className="actions">
                <Name strategy={strategy} canChange={canChange} />
                {using.length > 0 && (
                    <p>
                        <Icon shape="auto" />
                        Used with real money by <BotLinks bots={using} />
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
            <Triggers signals={strategy.signals} />
            <Warnings findings={findings} same={same} />
            {problem && <Problem>{problem}</Problem>}
            {canChange && (
                <div className="actions">
                    <button className="quiet" disabled={locked || busy} onClick={onChange}>
                        <Icon shape="change" />
                        Change
                    </button>
                    {!live && (
                        <Link className="plain" href={botPage(1, strategy.id)}>
                            <Icon shape="real" />
                            Use it with real money
                        </Link>
                    )}
                    <button className="plain" disabled={busy} onClick={() => router.post(`${url}/copy`, {}, options)}>
                        <Icon shape="copy" />
                        Copy
                    </button>
                    <details className="drop">
                        <Summary icon="remove">Delete</Summary>
                        {live ? (
                            <div>
                                <p>
                                    Real money follows this one, so it can&apos;t be deleted. Choose another strategy
                                    first for <BotLinks bots={using} />.
                                </p>
                            </div>
                        ) : (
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
                        )}
                    </details>
                </div>
            )}
        </section>
    );
}

/** The strategy's name, changed right where it is. */
export function Name({
    strategy,
    canChange,
    open = false,
}: {
    strategy: Strategy;
    canChange: boolean;
    open?: boolean;
}) {
    const { busy, problem, options, clear } = useAction();
    // Null while nobody is changing it.
    const [typed, setTyped] = useState<string | null>(open ? strategy.name : null);
    if (typed === null) {
        return (
            <>
                <h2>
                    <Icon shape="decide" />
                    {strategy.name}
                </h2>
                {canChange && (
                    <button
                        className="plain"
                        aria-label={`Edit name of “${strategy.name}”`}
                        onClick={() => setTyped(strategy.name)}
                    >
                        <Icon shape="edit" />
                        Edit name
                    </button>
                )}
            </>
        );
    }
    const close = () => {
        clear();
        setTyped(null);
    };

    return (
        <form
            className="actions rename"
            onSubmit={(event) => {
                event.preventDefault();
                if (typed.trim() === strategy.name) {
                    close();
                    return;
                }
                router.put(`/settings/strategies/${strategy.id}`, { name: typed }, { ...options, onSuccess: close });
            }}
        >
            {problem && <Problem>Not saved. {problem}</Problem>}
            <input
                type="text"
                aria-label="Its name"
                required
                autoFocus
                maxLength={40}
                disabled={busy}
                value={typed}
                onChange={(event) => setTyped(event.target.value)}
                onKeyDown={(event) => {
                    if (event.key === 'Escape') {
                        close();
                    }
                }}
            />
            <button className="button" disabled={busy}>
                <Icon shape="save" />
                {busy ? 'Saving…' : 'Save name'}
            </button>
            <button type="button" className="plain" disabled={busy} onClick={close}>
                <Icon shape="no" />
                Cancel
            </button>
        </form>
    );
}

/** Live bots by name, each linked to where its strategy is chosen. */
const BotLinks = ({ bots }: { bots: Following[] }) =>
    bots.map(({ id, name }, index) => (
        <Fragment key={id}>
            {index > 0 && ', '}
            <Link href={botPage(id)}>{name}</Link>
        </Fragment>
    ));
