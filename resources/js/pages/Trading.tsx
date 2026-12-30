import { Link, router, usePoll } from '@inertiajs/react';
import { Fragment, useState, type ReactNode } from 'react';

import { useAction } from '../action';
import { coinTone, type Colours } from '../colours';
import { Coin } from '../components/Account';
import Ask, { helpChoosing, type Draft as Question } from '../components/Ask';
import CheckKraken from '../components/CheckKraken';
import CodeInput from '../components/CodeInput';
import Facts from '../components/Facts';
import Icon, { type Shape } from '../components/Icon';
import NextCheck, { useOutlook } from '../components/NextCheck';
import LostBefore from '../components/LostBefore';
import PastPrices from '../components/PastPrices';
import Problem, { Hitch } from '../components/Problem';
import { ProtectionCheck, useProtection } from '../components/Protection';
import SettingsPage from '../components/SettingsPage';
import StrategyBar from '../components/StrategyBar';
import Summary from '../components/Summary';
import Trades, { type Trade } from '../components/Trades';
import Triggers from '../components/Triggers';
import Warnings from '../components/Warnings';
import Window from '../components/Window';
import { pounds, when } from '../format';
import { currencyName } from '../markets';
import {
    average,
    buying as buySignals,
    buyingBy,
    byHand,
    clash,
    differences,
    draftOf,
    follows,
    levelOf,
    limits,
    lossesToReach,
    lossLimit,
    needing,
    rulesOf,
    withSignals,
    selling,
    stopLoss,
    type ReadyMade,
    type Way,
    switchedOn,
    tradingPage,
    twin,
    wayOfDraft,
    workedOut,
    type Choice,
    type Difference,
    type Draft,
    type Field,
    type Half,
    type Needs,
    type Rules,
    type Strategy,
} from '../trading';
import { useWarning } from '../warning';

/** As in src/trading/guards.rs. */
export interface Guard {
    code: string;
    name: string;
    /** Null when only this website's own checks protect the coins. */
    stop: string | null;
    take: string | null;
    /** Someone cancelled it on Kraken, so it isn't put back. */
    cancelled: boolean;
    /** The coins are the person's now, and it is still being cancelled. */
    leaving: boolean;
}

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
    /** Stop-losses waiting on Kraken for the coins it bought. */
    guards: Guard[];
    /** The server's own limit in pounds. No page can change it. */
    cap: number | null;
    nextCheck: number | null;
    /** Pounds made or lost on closed trades. */
    made: number | null;
    orders: Trade[];
}

export default function Trading(props: Props) {
    usePoll(60_000);
    const { colours, rules, waiting, suggestion, orders, canChange } = props;
    const [question, setQuestion] = useState<Question | null>(null);
    const asked = waiting?.rules ?? rules;
    const saved = JSON.stringify(asked);

    return (
        <SettingsPage
            colours={colours}
            current="/settings/trading"
            ask={<Ask canChange={canChange} draft={question} />}
        >
            {props.bots.length > 1 && <Which bot={props.bot} bots={props.bots} />}
            <Status {...props}>
                <button className="quiet help-choosing" onClick={() => setQuestion({ text: helpChoosing })}>
                    <Icon shape="talk" />
                    Help me choose
                </button>
            </Status>
            {/* Starts again from what was saved or suggested. */}
            <Change key={`${props.bot} ${saved} ${suggestion?.id}`} {...props} asked={asked} saved={saved} />
            {orders.length > 0 && <Orders orders={orders} />}
            <HowItWorks cap={props.cap} />
        </SettingsPage>
    );
}

/** Chooses between the live bots. Each has its own settings, coins and switch. */
function Which({ bot, bots }: Pick<Props, 'bot' | 'bots'>) {
    return (
        <nav className="tabs which" aria-label="Live bots">
            {bots.map(({ id, name }) => (
                <Link key={id} href={tradingPage(id)} aria-current={id === bot ? 'page' : undefined}>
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
            {props.guards.length > 0 && <Guards guards={props.guards} />}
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
                            <section className="waiting" aria-labelledby="waiting">
                                <h2 id="waiting">
                                    <Icon shape="waiting" />
                                    Starts{' '}
                                    {when(waiting.at, {
                                        weekday: 'long',
                                        hour: '2-digit',
                                        minute: '2-digit',
                                    })}
                                </h2>
                                <Changes changes={differences(rules, waiting.rules, coins)} />
                                {canChange && (
                                    <button
                                        type="button"
                                        className="plain"
                                        disabled={saving}
                                        onClick={() =>
                                            router.delete(
                                                `/settings/trading/waiting${bot === 1 ? '' : `?bot=${bot}`}`,
                                                options,
                                            )
                                        }
                                    >
                                        <Icon shape="undo" />
                                        Cancel these
                                    </button>
                                )}
                                <p className="note">
                                    Cancelling keeps anything that is safer already.
                                    {!rules.coins.length && ' Until then it buys nothing.'}
                                </p>
                            </section>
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
                        <SignalLevels styles={ready.styles} {...field} />
                    </fieldset>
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

/** How typing one number, or any of the others, changes one half of the settings. */
function useHalf(half: Half, { draft, setDraft }: Pick<Editing, 'draft' | 'setDraft'>) {
    const leads = draft.leads[half];

    return {
        leads,
        /** Typing the one number. */
        lead: (next: Draft) => setDraft(leads ? workedOut(next, half) : next),
        /** Changing one by hand. */
        change: (next: Draft) => setDraft(byHand(next, half)),
        /** Works out the rest, even if it was chosen by hand. */
        settle: (next: Draft) => setDraft(workedOut(next, half)),
    };
}

/** A button that opens the rest of the settings in a window, and says so when one of them stops the form saving. */
function Advanced({
    title,
    about,
    unfinished,
    wide,
    children,
}: {
    title: string;
    about: string;
    /** Whether something in it is missing or out of range. */
    unfinished: boolean;
    wide?: boolean;
    children: ReactNode;
}) {
    const [open, setOpen] = useState(false);

    return (
        <>
            {unfinished && <Hitch role="status">A number under Advanced is missing or out of range.</Hitch>}
            <button type="button" className="quiet advanced" aria-haspopup="dialog" onClick={() => setOpen(true)}>
                <Icon shape="change" />
                Advanced
                <span className="note">{about}</span>
            </button>
            {open && (
                <Window icon="change" title={title} wide={wide} done onClose={() => setOpen(false)}>
                    {children}
                </Window>
            )}
        </>
    );
}

/** Ready-made strategies, and pictures of the one being made. Every part can be changed under Advanced. */
export function SignalLevels({
    styles,
    onStyle,
    ...field
}: Editing & { styles: ReadyMade['styles']; onStyle?: (name: string) => void }) {
    const { draft } = field;
    const [own, setOwn] = useState(false);
    const { leads, lead, change, settle } = useHalf('signals', field);
    // The coins have nothing to do with it.
    const typed = rulesOf({ ...draft, coins: ['any'] });
    // Whatever else is wrong, the stop-loss is in sight above.
    const unfinished = typed === null && levelOf(draft, 'stop_loss') !== null;

    return (
        <Group icon="decide" title="Pick a style" note="It fills in the whole strategy. You can change any of it.">
            <HowItBuys {...field} own={own} setOwn={setOwn} />
            <h3>How much can it fall?</h3>
            <fieldset className="choices styles" aria-label="Style">
                {styles.map(({ name, loss, about }) => (
                    <label key={name}>
                        <input
                            type="radio"
                            name="style"
                            checked={leads && levelOf(draft, 'stop_loss') === loss}
                            onChange={() => {
                                settle({ ...draft, levels: { ...draft.levels, stop_loss: String(loss) } });
                                setOwn(false);
                                onStyle?.(name);
                            }}
                        />
                        {name}
                        <span className="note">{about}</span>
                        <span className="rose">
                            <Icon shape="rising" />
                            Takes profit at {draft.made.rise[loss - 1]?.take_profit}%
                        </span>
                        <span className="fell">
                            <Icon shape="falling" />
                            Stop-loss at {loss}%
                        </span>
                    </label>
                ))}
            </fieldset>
            <Level field={{ ...stopLoss, label: 'Stop-loss' }} {...field} setDraft={lead} />
            {typed && <Triggers signals={typed} />}
            <p className="note">
                {leads
                    ? 'The rest follows your stop-loss. These are rules of thumb, so try them on past prices first.'
                    : 'This is your own mix. Pick a style to replace it.'}
            </p>
            <Advanced title="Every trigger" about="Every buy and sell trigger" unfinished={unfinished} wide>
                <SignalDetails {...field} setDraft={change} />
            </Advanced>
        </Group>
    );
}

/** The first choice in a strategy. It is worked out from the triggers that are on, so nothing else is saved. */
function HowItBuys({
    draft,
    setDraft,
    own,
    setOwn,
}: Editing & {
    /** Whether they asked for their own mix, though nothing has been changed yet. */
    own: boolean;
    setOwn: (own: boolean) => void;
}) {
    const way = own ? 'mix' : wayOfDraft(draft);
    const problem = clash(draft);
    const choose = (way: Way) => {
        setOwn(false);
        setDraft(buyingBy(draft, way));
    };

    return (
        <>
            <h3>How should it buy?</h3>
            <fieldset className="choices styles" aria-label="How it buys">
                <label>
                    <input type="radio" name="way" checked={way === 'rise'} onChange={() => choose('rise')} />
                    Follow a rise
                    <span className="note">Buys while the price is above its average. Sells when it falls below.</span>
                </label>
                <label>
                    <input type="radio" name="way" checked={way === 'dip'} onChange={() => choose('dip')} />
                    Buy a dip
                    <span className="note">
                        Buys after a fall from its recent high. We tested a simpler dip rule, and it failed.
                    </span>
                </label>
                <label>
                    <input type="radio" name="way" checked={way === 'mix'} onChange={() => setOwn(true)} />
                    My own mix
                    <span className="note">Choose any triggers you like, under Advanced.</span>
                </label>
            </fieldset>
            {problem && (
                <div className="repair">
                    <Hitch>
                        {problem === 'rise and dip'
                            ? 'It waits for a climb and a dip at the same time. That is rare, so it may hardly ever buy.'
                            : 'It buys dips, but also sells below its average, where most dips are. So it may miss most of them.'}
                    </Hitch>
                    <div className="actions">
                        {problem === 'rise and dip' && (
                            <button type="button" className="quiet" onClick={() => choose('rise')}>
                                <Icon shape="rising" />
                                Follow a rise instead
                            </button>
                        )}
                        <button type="button" className="quiet" onClick={() => choose('dip')}>
                            <Icon shape="falling" />
                            {problem === 'rise and dip' ? 'Buy a dip instead' : 'Stop selling below its average'}
                        </button>
                    </div>
                </div>
            )}
        </>
    );
}

/** Every trigger but the stop-loss, which stays on the page. */
export function SignalDetails(field: Editing) {
    const isWay = ({ key }: Field) => key === 'above_average' || key === 'dip';
    const { draft, setDraft } = field;

    return (
        <div className="details">
            <Group icon="buy" title="Buy triggers" note={needingNow(draft, 'buy_needs')}>
                <HowMany which="buy_needs" {...field} />
                {buySignals.filter(isWay).map((one) => (
                    <Level key={one.key} field={one} {...field} />
                ))}
                <h3>Safety checks, whichever way it buys</h3>
                {buySignals
                    .filter((one) => !isWay(one))
                    .map((one) => (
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
                {selling
                    .filter((one) => one !== stopLoss)
                    .map((one) => (
                        <Level key={one.key} field={one} {...field} />
                    ))}
                <Level field={{ ...average, help: `Used for buying and selling. ${average.help}` }} {...field} />
            </Group>
        </div>
    );
}

export function Changes({ changes, reasons = {} }: { changes: Difference[]; reasons?: Record<string, string> }) {
    return (
        <ul className="changes">
            {changes.map(({ key, text }) => (
                <li key={key}>
                    {text}
                    {reasons[key] && <span className="note">{reasons[key]}</span>}
                </li>
            ))}
        </ul>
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

export function Group({
    icon,
    title,
    note,
    children,
}: {
    icon: Shape;
    title: string;
    note: string;
    children: ReactNode;
}) {
    return (
        <section className="panel group" aria-label={title}>
            <header>
                <h2>
                    <Icon shape={icon} />
                    {title}
                </h2>
                <p className="note">{note}</p>
            </header>
            {children}
        </section>
    );
}

interface Editing {
    draft: Draft;
    setDraft: (draft: Draft) => void;
    errors: Record<string, string>;
    changes: Difference[];
}

export function Toggle({ label, on, onChange }: { label: string; on: boolean; onChange: (on: boolean) => void }) {
    return (
        <label className="toggle">
            <input type="checkbox" role="switch" checked={on} onChange={(event) => onChange(event.target.checked)} />
            {label}
        </label>
    );
}

export function Level({ field, draft, setDraft, errors, changes }: Editing & { field: Field }) {
    const { key, label, unit, min, max, start, help } = field;
    const on = draft.on[key];
    const problem = errors[`rules.${key}`];
    const about = [help && `${key}-help`, problem && `${key}-problem`].filter(Boolean).join(' ') || undefined;
    const input = (
        <span className="amount">
            {unit === '£' && <span aria-hidden="true">£</span>}
            <input
                id={key}
                type="number"
                inputMode="decimal"
                required
                disabled={!on}
                min={min}
                max={max}
                step={key === 'calm' ? 0.1 : 1}
                aria-label={start === undefined ? undefined : `${label}, level`}
                aria-describedby={about}
                aria-invalid={problem ? true : undefined}
                value={draft.levels[key]}
                onChange={(event) => setDraft({ ...draft, levels: { ...draft.levels, [key]: event.target.value } })}
            />
            {unit !== '£' && unit && <span>{unit}</span>}
        </span>
    );

    return (
        <div className={`level ${on ? '' : 'unused'} ${changes.some((one) => one.key === key) ? 'new' : ''}`}>
            {start === undefined ? (
                <label htmlFor={key}>{label}</label>
            ) : (
                <Toggle
                    label={label}
                    on={on}
                    onChange={(on) => setDraft({ ...draft, on: { ...draft.on, [key]: on } })}
                />
            )}
            {input}
            {help && (
                <p id={`${key}-help`} className="note">
                    {help}
                </p>
            )}
            {problem && (
                <p id={`${key}-problem`} className="wrong">
                    {problem}
                </p>
            )}
        </div>
    );
}

export const needingNow = (draft: Draft, which: Needs) => needing(which, draft[which], switchedOn(draft, which));

/** Chooses how many of a group's triggers must be met. There is nothing to choose with fewer than two switched on. */
export function HowMany({ which, draft, setDraft, errors, changes }: Editing & { which: Needs }) {
    const on = switchedOn(draft, which);
    if (on < 2) {
        return null;
    }
    const buys = which === 'buy_needs';
    const needs = Math.min(draft[which] ?? (buys ? on : 1), on);
    const problem = errors[`rules.${which}`];

    return (
        <div className={`level ${changes.some((one) => one.key === which) ? 'new' : ''}`}>
            <label htmlFor={which}>{buys ? 'Triggers needed to buy' : 'Triggers needed to sell'}</label>
            <select
                id={which}
                value={needs}
                onChange={(event) => {
                    const count = Number(event.target.value);
                    setDraft({ ...draft, [which]: count === (buys ? on : 1) ? null : count });
                }}
            >
                {Array.from({ length: on }, (_, i) => i + 1).map((count) => (
                    <option key={count} value={count}>
                        {count === on ? `All ${on}` : `Any ${count}`}
                    </option>
                ))}
            </select>
            {!buys && needs > 1 && (
                <p className="note">
                    Only the stop-loss waits on Kraken then. This website checks the others every five minutes.
                </p>
            )}
            {problem && <p className="wrong">{problem}</p>}
        </div>
    );
}

/** Coins, currency and amounts. The amounts follow from the loss limit until someone changes one by hand. */
export function Limits({
    cap,
    coins,
    mostCash,
    loss,
    ...field
}: Editing & {
    coins: Choice[];
    mostCash: string | null;
    cap?: number | null;
    /** The stop-loss that goes with them, in percent. Null while it is half typed. */
    loss: number | null;
}) {
    const { draft } = field;
    const { leads, lead, change, settle } = useHalf('amounts', field);
    const { levels } = draft;
    const limit = levelOf(draft, 'max_loss');
    const unfinished = amounts.some(({ key }) => levelOf(draft, key) === null);

    return (
        <>
            <Coins {...field} coins={coins} mostCash={mostCash} />
            <Level field={lossLimit} {...field} setDraft={lead} />
            <div className="worked-out" aria-live="polite">
                <Facts
                    facts={[
                        { icon: 'buy', name: 'Each order', value: `£${levels.biggest_buy}` },
                        { icon: 'clock', name: 'In 24 hours', value: `£${levels.most_a_day}` },
                        { icon: 'pounds', name: 'Kept as cash', value: `${100 - Number(levels.most_in_coins)}%` },
                        { icon: 'share', name: 'In one coin', value: `${levels.most_in_one}%` },
                        ...(cap == null
                            ? []
                            : [{ icon: 'limit' as const, name: 'Ceiling for all live bots', value: pounds(cap) }]),
                    ]}
                />
                <p className="note">
                    {leads
                        ? 'Filled in from your limit.'
                        : 'You chose these by hand, so your limit does not change them.'}
                    {limit !== null &&
                        loss !== null &&
                        !unfinished &&
                        ` About ${lossesToReach(limit, Number(levels.biggest_buy), loss)} losing trades in a row would reach it.`}
                </p>
                {!leads && (
                    <button type="button" className="quiet" disabled={limit === null} onClick={() => settle(draft)}>
                        <Icon shape="choose" />
                        Work them out for me
                    </button>
                )}
            </div>
            <Advanced title="Order size and shares" about="Order size and shares" unfinished={unfinished}>
                <div className="group">
                    <AmountDetails {...field} setDraft={change} />
                </div>
            </Advanced>
        </>
    );
}

const amounts = limits.filter((one) => one !== lossLimit);

/** Every amount but the loss limit, which stays on the page. */
export function AmountDetails(field: Editing) {
    return amounts.map((one) => (
        <Fragment key={one.key}>
            <Level field={one} {...field} />
            {one.key === 'most_in_coins' && <Fiat {...field} />}
        </Fragment>
    ));
}

/** What isn't allowed in crypto stays as cash, so changing either moves the other. */
function Fiat({ draft, setDraft }: Editing) {
    const rest = (typed: string) => (typed.trim() === '' ? '' : String(100 - Number(typed)));

    return (
        <div className="level">
            <label htmlFor="fiat">% Fiat</label>
            <span className="amount">
                <input
                    id="fiat"
                    type="number"
                    inputMode="numeric"
                    required
                    min={0}
                    max={99}
                    step={1}
                    aria-describedby="fiat-help"
                    value={rest(draft.levels.most_in_coins)}
                    onChange={(event) =>
                        setDraft({
                            ...draft,
                            levels: { ...draft.levels, most_in_coins: rest(event.target.value) },
                        })
                    }
                />
                <span>%</span>
            </span>
            <p id="fiat-help" className="note">
                Left as cash. The two always add up to 100.
            </p>
        </div>
    );
}

function Coins({ draft, setDraft, errors, coins, mostCash }: Editing & { coins: Choice[]; mostCash: string | null }) {
    const choose = (code: string, on: boolean) => {
        const chosen = coins.map((coin) => coin.code).filter((one) => (one === code ? on : draft.coins.includes(one)));
        setDraft({ ...draft, coins: chosen });
    };
    const problem = errors['rules.coins'] ?? errors['rules.currency'];

    return (
        <>
            <fieldset className="choices">
                <legend>Coins it may buy</legend>
                {coins.map(({ code, name }) => (
                    <label key={code} style={coinTone(code)}>
                        <input
                            type="checkbox"
                            checked={draft.coins.includes(code)}
                            onChange={(event) => choose(code, event.target.checked)}
                        />
                        <Coin code={code} />
                        {name}
                    </label>
                ))}
                {!draft.coins.length && <p className="wrong">Choose at least one.</p>}
                {problem && <p className="wrong">{problem}</p>}
                <p className="note">To add another, watch it on the front page first.</p>
            </fieldset>
            <div className="level">
                <label htmlFor="currency">Trading currency</label>
                <select
                    id="currency"
                    value={draft.currency}
                    onChange={(event) => setDraft({ ...draft, currency: event.target.value })}
                >
                    {['GBP', 'USD', 'EUR'].map((code) => (
                        <option key={code} value={code}>
                            {currencyName(code)}
                        </option>
                    ))}
                </select>
                {mostCash && mostCash !== draft.currency && (
                    <p className="note">Most of your free cash is in {currencyName(mostCash)}.</p>
                )}
            </div>
        </>
    );
}

function Orders({ orders }: { orders: Trade[] }) {
    return (
        <section className="panel automatic-orders" aria-labelledby="orders">
            <h2 id="orders">
                <Icon shape="history" />
                What it has done
            </h2>
            <Trades trades={orders} />
        </section>
    );
}

export function Guards({ guards }: { guards: Guard[] }) {
    return (
        <ul className="guards">
            {guards.map(({ code, name, stop, take, cancelled, leaving }) => (
                <li key={code}>
                    <Icon shape={stop && !leaving ? 'shield' : 'warning'} />
                    {leaving
                        ? `The stop-loss for your ${name} is still being cancelled on Kraken. Until then it sells at ${stop}.`
                        : stop
                          ? `Waiting on Kraken: sells the ${name} if it falls to ${stop}${take ? `, or rises to ${take}` : ''}. It works even if this website is down.`
                          : cancelled
                            ? `Someone cancelled the stop-loss for ${name} on Kraken. Only this website's checks protect it now, every five minutes.`
                            : `No stop-loss is waiting on Kraken for ${name} yet. This website checks it every five minutes.`}
                </li>
            ))}
        </ul>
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
