import { Fragment, useState, type ReactNode } from 'react';

import { coinTone } from '../colours';
import { pounds } from '../format';
import { currencyName } from '../markets';
import {
    average,
    buying as buySignals,
    buyingBy,
    byHand,
    clash,
    levelOf,
    limits,
    lossesToReach,
    lossLimit,
    needing,
    rulesOf,
    selling,
    stopLoss,
    switchedOn,
    wayOfDraft,
    workedOut,
    type Choice,
    type Difference,
    type Draft,
    type Field,
    type Half,
    type Needs,
    type ReadyMade,
    type Way,
} from '../trading';
import { Coin } from './Account';
import Facts from './Facts';
import Icon, { type Shape } from './Icon';
import { Hitch } from './Problem';
import Triggers from './Triggers';
import Window from './Window';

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
