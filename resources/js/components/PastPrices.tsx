import { useHttp } from '@inertiajs/react';
import { useState } from 'react';

import { date, pounds } from '../format';
import { describe, type Rules, type Trigger } from '../trading';
import { explain } from './Ask';
import Icon from './Icon';
import { Hitch } from './Problem';

/** Pounds are whole numbers scaled by 10^8, and days are UTC seconds, as in src/trading/past.rs. */
export interface Past {
    from: number;
    to: number;
    start: number;
    made: number;
    worst_fall: number;
    trades: number;
    good: number;
    still_open: number;
    stopped: number | null;
    kept: number;
    kept_worst_fall: number;
    /** Whether most days had hourly prices. */
    by_hour: boolean;
}

/** On how many days a strategy could have bought, before its limits and the wait between trades. */
export interface Chances {
    days: number;
    /** Days each buy trigger was met. */
    each: [Trigger['key'], number][];
    /** Days enough of them were met at the same time. */
    together: number;
    /** The same, leaving out days it would have sold again at once. It never buys then. */
    buys: number;
}

type WithChances = Past & {
    chances: Chances | null;
    /** The same for the settings in use. Null when they are these. */
    now: Past | null;
};

interface Tried {
    key: string;
    past: WithChances | null;
    problem: string | null;
}

export const money = (amount: number) => pounds(Math.abs(amount) / 1e8);
export const gain = (amount: number) => (amount < 0 ? `Lost ${money(amount)}` : `Made ${money(amount)}`);

/** Tries whatever is in the form, saved or not. Pass null while something typed is missing or out of range. */
export default function PastPrices({ rules, bot }: { rules: Rules | null; bot: number }) {
    const http = useHttp<Record<string, never>, WithChances | null>({});
    const [tried, setTried] = useState<Tried | null>(null);
    const key = JSON.stringify(rules);

    const look = () => {
        const fail = (problem: string) => {
            setTried({ key, past: null, problem });
            return false;
        };
        http.transform(() => ({ rules, bot }) as unknown as Record<string, never>);
        // Every failure is already shown by the callbacks.
        http.post('/settings/trading/past-prices', {
            onSuccess: (past: WithChances | null) =>
                setTried({ key, past, problem: past ? null : "There aren't enough past prices for that coin yet." }),
            onError: (errors: Record<string, string>) => void fail(Object.values(errors)[0]),
            onHttpException: (response: { status: number; data: string }) =>
                fail(explain(response.status, response.data)),
            onNetworkError: () => fail("The website can't be reached."),
        }).catch(() => {});
    };

    return (
        <div className="past">
            {tried?.key === key && tried.past && (
                <>
                    <Result past={tried.past} now={tried.past.now} rules={rules} />
                    {rules && tried.past.chances && <HowOften chances={tried.past.chances} rules={rules} />}
                </>
            )}
            {tried?.key === key && tried.problem && <Hitch role="alert">{tried.problem}</Hitch>}
            {tried?.key !== key && (
                <button type="button" className="quiet" disabled={!rules || http.processing} onClick={look}>
                    <Icon shape="history" />
                    {http.processing ? 'Trying…' : 'Try on past prices'}
                </button>
            )}
        </div>
    );
}

export function Result({ past, now = null, rules }: { past: Past; now?: Past | null; rules: Rules | null }) {
    const months = Math.round((past.to - past.from) / 86_400 / 30.4);
    const facts = [
        { name: 'These settings', made: past.made, fall: past.worst_fall },
        ...(now ? [{ name: 'The ones you use now', made: now.made, fall: now.worst_fall }] : []),
        { name: 'Buying once and keeping it', made: past.kept, fall: past.kept_worst_fall },
    ];

    return (
        <section aria-labelledby="past">
            <h3 id="past">
                <Icon shape="history" />
                The last {months} months
            </h3>
            <ul className="cards">
                {facts.map(({ name, made, fall }) => (
                    <li key={name} className="card">
                        <p>{name}</p>
                        <p className={made < 0 ? 'does fell' : 'does rose'}>{gain(made)}</p>
                        <p className="note">Down {money(fall)} at worst.</p>
                    </li>
                ))}
            </ul>
            <p>
                {past.trades + past.still_open === 0
                    ? "It wouldn't have bought anything."
                    : `${past.trades} finished ${past.trades === 1 ? 'trade' : 'trades'}, ${past.good} with a gain.${past.still_open ? ` ${past.still_open} still open.` : ''}`}
                {past.stopped !== null && ` It reached your loss limit on ${date(past.stopped)} and stopped buying.`}
            </p>
            <p className="note">
                A rough guide, from {past.by_hour ? 'hourly' : 'daily'} prices
                {rules && ` and £${rules.biggest_buy} a buy`}. It can&apos;t show what comes next.
            </p>
        </section>
    );
}

/** How often its buy triggers were met, so the one that holds it back is easy to see. */
export function HowOften({ chances, rules }: { chances: Chances; rules: Rules }) {
    const { days, each, together, buys } = chances;
    const names = new Map(describe(rules).buys.map(({ key, name }) => [key, name]));
    const refused = together - buys;

    return (
        <section aria-labelledby="often">
            <h3 id="often">
                <Icon shape="buy" />
                It could have bought on {buys} of {days} days
            </h3>
            <ul className="cards">
                {each.map(([key, met]) => (
                    <li key={key} className="card">
                        <p>{names.get(key)}</p>
                        <p>{met === 1 ? '1 day' : `${met} days`}</p>
                    </li>
                ))}
                {each.length > 1 && (
                    <li className="card">
                        <p>{rules.buy_needs === null ? 'All at once' : `Any ${rules.buy_needs} at once`}</p>
                        <p>{together === 1 ? '1 day' : `${together} days`}</p>
                    </li>
                )}
            </ul>
            {refused > 0 && (
                <p>
                    On {refused} {refused === 1 ? 'day' : 'days'} it had enough reasons to buy, but would have sold
                    again at once. It never buys then.
                </p>
            )}
            <p className="note">
                {rules.coins.length > 1 && 'A day counts if it was true for any of your coins. '}
                Your limits and the wait between trades would make it buy less often.
            </p>
        </section>
    );
}
