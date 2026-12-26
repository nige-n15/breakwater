import { useHttp } from '@inertiajs/react';
import { useState } from 'react';

import { date, pounds } from '../format';
import type { Rules } from '../trading';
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

interface Tried {
    key: string;
    past: Past | null;
    problem: string | null;
}

export const money = (amount: number) => pounds(Math.abs(amount) / 1e8);
export const gain = (amount: number) => (amount < 0 ? `Lost ${money(amount)}` : `Made ${money(amount)}`);

/** Tries whatever is in the form, saved or not. Pass null while something typed is missing or out of range. */
export default function PastPrices({ rules }: { rules: Rules | null }) {
    const http = useHttp<Record<string, never>, Past | null>({});
    const [tried, setTried] = useState<Tried | null>(null);
    const key = JSON.stringify(rules);

    const look = () => {
        const fail = (problem: string) => {
            setTried({ key, past: null, problem });
            return false;
        };
        http.transform(() => ({ rules }) as unknown as Record<string, never>);
        // Every failure is already shown by the callbacks.
        http.post('/settings/trading/past-prices', {
            onSuccess: (past: Past | null) =>
                setTried({ key, past, problem: past ? null : "There aren't enough past prices for that coin yet." }),
            onError: (errors: Record<string, string>) => void fail(Object.values(errors)[0]),
            onHttpException: (response: { status: number; data: string }) =>
                fail(explain(response.status, response.data)),
            onNetworkError: () => fail("The website can't be reached."),
        }).catch(() => {});
    };

    return (
        <div className="past">
            {tried?.key === key && (tried.past ? <Result past={tried.past} rules={rules} /> : null)}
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

export function Result({ past, rules }: { past: Past; rules: Rules | null }) {
    const months = Math.round((past.to - past.from) / 86_400 / 30.4);
    const facts = [
        { name: 'These settings', made: past.made, fall: past.worst_fall },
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
