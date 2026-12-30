import { Link, router, usePoll } from '@inertiajs/react';
import { useState, type ReactNode } from 'react';

import { useAction } from '../action';
import type { Colours } from '../colours';
import Ask, { helpChoosing, type Draft as Question } from '../components/Ask';
import CheckKraken from '../components/CheckKraken';
import CodeInput from '../components/CodeInput';
import Icon, { type Shape } from '../components/Icon';
import { Group, Limits } from '../components/Levels';
import LostBefore from '../components/LostBefore';
import NextCheck, { useOutlook } from '../components/NextCheck';
import PastPrices from '../components/PastPrices';
import Problem from '../components/Problem';
import { ProtectionCheck, useProtection } from '../components/Protection';
import SettingsPage from '../components/SettingsPage';
import StartsLater, { Changes } from '../components/StartsLater';
import StrategyBar from '../components/StrategyBar';
import Summary from '../components/Summary';
import Triggers from '../components/Triggers';
import Warnings from '../components/Warnings';
import { pounds } from '../format';
import {
    botPage,
    differences,
    draftOf,
    follows,
    levelOf,
    rulesOf,
    twin,
    withSignals,
    type Choice,
    type Difference,
    type Draft,
    type ReadyMade,
    type Rules,
    type Strategy,
} from '../trading';
import { useWarning } from '../warning';

export interface Props {
    colours: Colours | null;
    canChange: boolean;
    hasTwoFactor: boolean;
    /** Which live bot this is, and all of them with the strategy each follows. */
    bot: number;
    bots: { id: number; name: string; strategy: number | null }[];
    rules: Rules;
    /** Nobody has saved any settings yet. */
    untouched: boolean;
    /** The currency with the most free cash, if that is known. */
    mostCash: string | null;
    /** Riskier settings that start later. */
    waiting: { rules: Rules; at: number } | null;
    /** From the assistant, for this person only. Nothing uses it until it is saved. */
    suggestion: { id: number; rules: Rules; reasons: Record<string, string> } | null;
    strategies: Strategy[];
    ready: ReadyMade;
    /** The strategy it follows. */
    using: number | null;
    /** A strategy to fill in, chosen on the Strategies page. */
    fill: number | null;
    coins: Choice[];
    buying: boolean;
    lostOut: boolean;
    halted: string | null;
    problem: string | null;
    started: boolean;
    holding: boolean;
    /** The server's own limit in pounds. No page can change it. */
    cap: number | null;
    nextCheck: number | null;
    /** Pounds made or lost on closed trades. */
    made: number | null;
}

/** One live bot: its coins, its limits, the strategy it follows and its switch. What it is doing is on the Trading page. */
export default function LiveBot(props: Props) {
    usePoll(60_000);
    const { colours, rules, waiting, suggestion, canChange } = props;
    const [question, setQuestion] = useState<Question | null>(null);
    const asked = waiting?.rules ?? rules;
    const saved = JSON.stringify(asked);

    return (
        <SettingsPage
            colours={colours}
            current="/settings/trading"
            ask={<Ask canChange={canChange} draft={question} />}
        >
            <p>
                <Link className="plain" href="/settings/trading">
                    <Icon shape="back" />
                    See what your bots are doing
                </Link>
            </p>
            {props.bots.length > 1 && <Which bot={props.bot} bots={props.bots} />}
            <Status {...props}>
                <button className="quiet help-choosing" onClick={() => setQuestion({ text: helpChoosing })}>
                    <Icon shape="talk" />
                    Help me choose
                </button>
            </Status>
            {/* Starts again from what was saved or suggested. */}
            <Change key={`${props.bot} ${saved} ${suggestion?.id}`} {...props} asked={asked} saved={saved} />
            <HowItWorks cap={props.cap} />
        </SettingsPage>
    );
}

/** Chooses between the live bots. Each has its own settings, coins and switch. */
function Which({ bot, bots }: Pick<Props, 'bot' | 'bots'>) {
    return (
        <nav className="tabs which" aria-label="Live bots">
            {bots.map(({ id, name }) => (
                <Link key={id} href={botPage(id)} aria-current={id === bot ? 'page' : undefined}>
                    <Icon shape="robot" />
                    {name}
                </Link>
            ))}
        </nav>
    );
}

function Status({ children, ...props }: Props & { children: ReactNode }) {
    const { canChange, buying, lostOut, halted, problem, holding, cap, made, bots } = props;
    const name = bots.length > 1 ? bots.find(({ id }) => id === props.bot)?.name : undefined;
    const it = name ? `“${name}”` : 'Automatic trading';
    const [icon, words]: [Shape, string] = halted
        ? ['stop', 'Automatic trading has halted']
        : buying
          ? ['auto', `${it} is on`]
          : holding
            ? ['pause', 'Not buying. It still sells what it bought']
            : ['off', `${it} is off`];

    return (
        <section className="bare status" aria-label="Automatic trading">
            {halted && (
                <CheckKraken canChange={canChange}>
                    <p>
                        {halted}. Nothing more is bought or sold until you have looked at your orders on Kraken, except
                        by a stop-loss already waiting there.
                    </p>
                </CheckKraken>
            )}
            {lostOut && <Problem alert={false}>It reached your loss limit, so it stopped buying.</Problem>}
            {!halted && problem && <Problem alert={false}>The last check didn&apos;t finish. {problem}</Problem>}
            {cap === null && (
                <Problem alert={false}>
                    It can&apos;t buy until LIVE_MAX_GBP, the most it may ever use, is set in Coolify.
                </Problem>
            )}
            <span className="money real">
                <Icon shape="real" />
                Real money
            </span>
            <p className={halted ? 'state halted' : buying ? 'state automatic' : 'state'}>
                <Icon shape={icon} />
                {words}
            </p>
            {made !== null && made !== 0 && (
                <p>
                    {made > 0 ? 'Made' : 'Lost'} <b>{pounds(Math.abs(made))}</b> on finished trades, after fees.
                </p>
            )}
            {canChange && !halted && !buying && <Start {...props} />}
            {canChange && (buying || holding) && <Stop {...props} />}
            {children}
        </section>
    );
}

function Start({ bot, hasTwoFactor, cap, rules, coins, bots }: Props) {
    const protection = useProtection(rules);
    const { busy, errors, options } = useAction();
    const [code, setCode] = useState('');
    const warning = useWarning(JSON.stringify([bot, rules]));
    const { lost: _, ...problems } = errors;
    if (!hasTwoFactor) {
        return <NeedsPhone>You need two-step sign-in to switch it on.</NeedsPhone>;
    }

    return (
        <details className="drop">
            <Summary icon="play">Switch it on</Summary>
            <form
                onSubmit={(event) => {
                    event.preventDefault();
                    router.post(
                        '/automatic-trading',
                        { bot, code, anyway: warning.agreed },
                        {
                            ...options,
                            onSuccess: () => setCode(''),
                            onError: (errors) => {
                                options.onError(errors);
                                warning.note(errors);
                                if (errors.code) {
                                    setCode('');
                                }
                            },
                        },
                    );
                }}
            >
                <p>
                    It will buy and sell with <b>real money</b>, without asking you each time
                    {cap !== null &&
                        `, using up to ${pounds(cap)} in total${bots.length > 1 ? ' between all your live bots' : ''}`}
                    . You could lose it.
                </p>
                <ProtectionCheck seen={protection} rules={rules} coins={coins} />
                {Object.values(problems)
                    .slice(0, 1)
                    .map((why) => (
                        <Problem key={why}>{why}</Problem>
                    ))}
                <LostBefore warning={warning} not="Not switched on yet" anyway="switch it on" />
                <CodeInput label="The 6 digits in your authenticator app" value={code} onChange={setCode} />
                {!protection.checked && <p className="note">Check your protection first.</p>}
                <button className="button" disabled={busy || cap === null || !protection.checked}>
                    <Icon shape="play" />
                    {busy ? 'Checking with Kraken…' : 'Switch it on'}
                </button>
            </form>
        </details>
    );
}

export function NeedsPhone({ children }: { children: ReactNode }) {
    return (
        <p>
            {children}{' '}
            <Link className="plain" href="/settings/two-factor">
                <Icon shape="phone" />
                Set it up
            </Link>
        </p>
    );
}

/** Leave `bot` out to stop every one of them. */
export function Stop({ bot, buying, holding }: { bot?: number; buying: boolean; holding: boolean }) {
    const { busy, problem, options } = useAction();
    const all = bot === undefined;
    const stop = (hand_over: boolean) =>
        router.delete('/automatic-trading', {
            ...options,
            data: all ? { hand_over } : { bot, hand_over },
        });

    return (
        <>
            {problem && <Problem>Not stopped. {problem}</Problem>}
            {buying && (
                <button className="button stop" disabled={busy} onClick={() => stop(!holding)}>
                    <Icon shape="stop" />
                    {all ? 'Stop all buying' : holding ? 'Stop buying' : 'Switch it off'}
                </button>
            )}
            {holding && (
                <details className="drop">
                    <Summary icon="off">{all ? 'Stop everything completely' : 'Stop completely'}</Summary>
                    <div>
                        <p>
                            {all ? 'They sell nothing. The coins they' : 'It sells nothing. The coins it'} bought stay
                            on Kraken, and you decide when to sell them. Their stop-losses on Kraken are cancelled, so
                            nothing protects them after that.
                        </p>
                        <button className="button stop" disabled={busy} onClick={() => stop(true)}>
                            <Icon shape="off" />
                            Stop, and leave the coins to me
                        </button>
                    </div>
                </details>
            )}
        </>
    );
}

function Change(props: Props & { asked: Rules; saved: string }) {
    const {
        canChange,
        hasTwoFactor,
        rules,
        waiting,
        suggestion,
        strategies,
        ready,
        using,
        coins,
        buying,
        holding,
        halted,
        started,
        asked,
        saved,
        bot,
        bots,
    } = props;
    const filled = strategies.find(({ id }) => id === props.fill);
    const [draft, setDraft] = useState<Draft>(() =>
        draftOf(
            {
                ...(filled ? withSignals(asked, filled.signals) : (suggestion?.rules ?? asked)),
                ...(props.untouched && !suggestion && props.mostCash && { currency: props.mostCash }),
            },
            ready,
        ),
    );
    const [strategy, setStrategy] = useState(filled?.id ?? using);
    const [code, setCode] = useState('');
    const { busy: saving, errors, options, clear } = useAction();
    const typed = rulesOf(draft);
    const changes = typed ? differences(asked, typed, coins) : [];
    const changed = changes.length > 0;
    // Two strategies can have the same settings, so choosing another is a change of its own.
    const unsaved = changed || strategy !== using;
    const picked = strategies.find(({ id }) => id === strategy);
    const edited = picked !== undefined && typed !== null && !follows(typed, picked);
    // Other live bots follow a change to the strategy too.
    const others = bots.filter((one) => one.id !== bot && one.strategy !== null && one.strategy === strategy);
    const protection = useProtection(canChange ? typed : null);
    const seen = useOutlook(canChange && changed ? typed : null, saved, bot);
    const needsCode = changed && ((seen.current && seen.outlook?.needsCode) || errors.code !== undefined);
    const field = { draft, setDraft, errors, changes };
    const warning = useWarning(JSON.stringify(typed));

    const save = (rules: Rules, strategy: number | null) => {
        router.put(
            '/settings/trading',
            { bot, rules: { ...rules }, code: code || null, strategy, anyway: warning.agreed },
            {
                ...options,
                onSuccess: () => setCode(''),
                onError: (errors) => {
                    options.onError(errors);
                    warning.note(errors);
                    if (errors.code) {
                        setCode('');
                    }
                },
            },
        );
    };

    return (
        <>
            {suggestion && (
                <div className="bare notice">
                    <Suggestion
                        changes={differences(asked, suggestion.rules, coins)}
                        reasons={suggestion.reasons}
                        filled={typed !== null && differences(typed, suggestion.rules, coins).length === 0}
                        onFill={() => setDraft(draftOf(suggestion.rules, ready))}
                    />
                </div>
            )}
            <StrategyBar
                strategies={strategies}
                chosen={strategy}
                using={using}
                rules={typed}
                canChange={canChange}
                shared={others.length > 0}
                onChoose={(one) => {
                    setDraft(draftOf(withSignals(typed ?? asked, one.signals), ready));
                    setStrategy(one.id);
                }}
                onSaved={setStrategy}
            />
            <div className="trading">
                <NextCheck
                    seen={seen}
                    buying={buying && !halted}
                    holding={holding && !halted}
                    changed={changed}
                    ready={typed !== null}
                    at={props.nextCheck}
                >
                    {canChange && <PastPrices rules={typed} bot={bot} />}
                </NextCheck>
                <form
                    onSubmit={(event) => {
                        event.preventDefault();
                        if (typed) {
                            save(typed, strategy);
                        }
                    }}
                >
                    {waiting && (
                        <div className="bare notice">
                            <StartsLater {...{ bot, rules, waiting, coins, canChange }} />
                        </div>
                    )}
                    <fieldset className="levels" disabled={!canChange || saving}>
                        <Group icon="limit" title="Spending limits" note="It never buys past any of these.">
                            <Limits
                                {...field}
                                coins={coins}
                                mostCash={props.mostCash}
                                cap={props.cap}
                                loss={levelOf(draft, 'stop_loss')}
                            />
                        </Group>
                    </fieldset>
                    <Group icon="decide" title="When it trades" note="This comes from its strategy.">
                        <Triggers signals={typed ?? asked} />
                        {canChange && (
                            <p>
                                {strategy === null ? (
                                    'It follows no strategy now. Choose one above, or save these as a new one.'
                                ) : (
                                    <Link href="/settings/strategies">Change it on the Strategies page</Link>
                                )}
                            </p>
                        )}
                    </Group>
                    {canChange && (
                        <div className={unsaved ? 'panel save-bar changed' : 'panel save-bar'}>
                            {Object.entries(errors)
                                .filter(([name]) => name !== 'lost')
                                .map(([name, why]) => (
                                    <Problem key={name}>Not saved. {why}</Problem>
                                ))}
                            <LostBefore warning={warning} not="Not saved yet" anyway="save it" />
                            {changed && <Changes changes={changes} />}
                            {picked && strategy === using && edited && (
                                <p>Automatic trading uses the strategy “{picked.name}”, so this changes both.</p>
                            )}
                            {picked && strategy !== using && (
                                <p>
                                    Automatic trading will use the strategy “{picked.name}”
                                    {edited && ', and your changes are saved to it'}.
                                </p>
                            )}
                            {edited && others.length > 0 && (
                                <p>
                                    <b>
                                        {others.map(({ name }) => `“${name}”`).join(', ')}{' '}
                                        {others.length === 1 ? 'follows' : 'follow'} this strategy with real money, so{' '}
                                        {others.length === 1 ? 'it changes' : 'they change'} too.
                                    </b>
                                </p>
                            )}
                            {typed && (
                                <ProtectionCheck
                                    seen={protection}
                                    rules={typed}
                                    coins={coins}
                                    onFill={(rules) => setDraft(draftOf(rules, ready))}
                                />
                            )}
                            {typed && seen.outlook && (
                                <Warnings
                                    findings={seen.outlook.findings}
                                    same={twin(typed, strategies, strategy)}
                                    breakEven={seen.outlook.breakEven}
                                />
                            )}
                            {needsCode &&
                                (hasTwoFactor ? (
                                    <>
                                        <p>This takes more risk, so that part needs a code and starts in 24 hours.</p>
                                        <CodeInput
                                            label="The 6 digits in your authenticator app"
                                            value={code}
                                            onChange={setCode}
                                        />
                                    </>
                                ) : (
                                    <NeedsPhone>This takes more risk, so it needs two-step sign-in.</NeedsPhone>
                                ))}
                            {changed && !needsCode && seen.current && seen.outlook?.delayed && (
                                <p>
                                    This takes more risk, so that part doesn&apos;t start straight away. It waits a day.
                                </p>
                            )}
                            <button
                                className="button"
                                disabled={saving || (typed !== null && !unsaved) || (needsCode && !hasTwoFactor)}
                            >
                                <Icon shape="save" />
                                {saving ? 'Saving…' : typed && !unsaved ? 'Saved' : 'Save settings'}
                            </button>
                            {(unsaved || !typed) && (
                                <button
                                    type="button"
                                    className="plain"
                                    disabled={saving}
                                    onClick={() => {
                                        setDraft(draftOf(asked, ready));
                                        setStrategy(using);
                                        clear();
                                    }}
                                >
                                    <Icon shape="undo" />
                                    Undo
                                </button>
                            )}
                            {changed && !needsCode && started && (buying || holding) && (
                                <p className="note">Used from the next check-in.</p>
                            )}
                        </div>
                    )}
                </form>
            </div>
        </>
    );
}

function Suggestion({
    changes,
    reasons,
    filled,
    onFill,
}: {
    changes: Difference[];
    reasons: Record<string, string>;
    /** Whether the form below still shows exactly these. */
    filled: boolean;
    onFill: () => void;
}) {
    const { busy, problem, options } = useAction();

    return (
        <section className="waiting" aria-labelledby="suggested">
            <h2 id="suggested">
                <Icon shape="robot" />
                The assistant suggests
            </h2>
            <Changes changes={changes} reasons={reasons} />
            {problem && <Problem>{problem}</Problem>}
            <div className="actions">
                {filled ? (
                    <p>Filled in below. Nothing changes until you save.</p>
                ) : (
                    <button type="button" className="button" onClick={onFill}>
                        <Icon shape="choose" />
                        Fill them in
                    </button>
                )}
                <button
                    type="button"
                    className="plain"
                    disabled={busy}
                    onClick={() => router.delete('/settings/trading/suggestion', options)}
                >
                    <Icon shape="no" />
                    No thanks
                </button>
            </div>
        </section>
    );
}

function HowItWorks({ cap }: { cap: number | null }) {
    return (
        <details className="panel how">
            <Summary icon="help">What it can&apos;t do</Summary>
            <ul>
                <li>It can&apos;t promise a gain. These settings only limit how much it can lose.</li>
                <li>
                    Its stop-loss and take-profit wait on Kraken, so they work even if this website is down. Its other
                    reasons to sell are checked here every five minutes. In a sudden drop you can still lose more than
                    your stop-loss.
                </li>
                <li>It never sells coins it didn&apos;t buy.</li>
                {cap !== null && (
                    <li>It can never use more than {pounds(cap)}. Only LIVE_MAX_GBP in Coolify changes that.</li>
                )}
            </ul>
        </details>
    );
}
