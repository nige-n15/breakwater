import { useHttp } from '@inertiajs/react';
import { useEffect, useEffectEvent, useState, type ReactNode } from 'react';

import { coinTone } from '../colours';
import { when } from '../format';
import type { Finding, Rules } from '../trading';
import { Coin } from './Account';
import { explain } from './Ask';
import Compare, { type Sum } from './Compare';
import Icon, { type Shape } from './Icon';
import { Hitch } from './Problem';
import Summary from './Summary';

export interface Decision {
    code: string;
    name: string;
    action: 'buy' | 'sell' | 'hold' | 'wait';
    amount: string | null;
    reason: string;
    /** The reason as figures. Empty when only words will do. */
    sums: Sum[];
    checks: { name: string; ok: boolean; needed: boolean; detail: string; sum: Sum | null }[];
}

/** What a save would need, and what is worth knowing first. */
export interface Preview {
    delayed: boolean;
    needsCode: boolean;
    findings: Finding[];
}

export interface Outlook extends Preview {
    decisions: Decision[];
    breakEven: string;
}

interface Seen<T> {
    key: string;
    outlook: T | null;
    problem: string | null;
}

/**
 * Asks the server what the next check would do, soon after the settings stop changing and once a minute after that.
 * Pass null for the saved settings.
 */
export function useOutlook<T extends Preview = Outlook>(
    rules: Rules | null,
    saved: string,
    bot = 1,
    url = '/settings/trading/outlook',
) {
    const key = rules ? JSON.stringify(rules) : saved;
    const http = useHttp<Record<string, never>, T>({});
    const [seen, setSeen] = useState<Seen<T>>({ key, outlook: null, problem: null });

    const look = useEffectEvent(() => {
        if (document.hidden) {
            return;
        }
        const fail = (problem: string) => {
            setSeen({ key, outlook: null, problem });
            return false;
        };
        const callbacks = {
            onSuccess: (outlook: T) => setSeen({ key, outlook, problem: null }),
            onError: (errors: Record<string, string>) => void fail(Object.values(errors)[0]),
            onHttpException: (response: { status: number; data: string }) =>
                fail(explain(response.status, response.data)),
            onNetworkError: () => fail("The website can't be reached."),
        };
        http.transform(() => (rules ? { rules, bot } : {}) as Record<string, never>);
        // Every failure is already shown by the callbacks above.
        (rules ? http.post(url, callbacks) : http.get(bot === 1 ? url : `${url}?bot=${bot}`, callbacks)).catch(
            () => {},
        );
    });

    useEffect(() => {
        const first = setTimeout(() => look(), 500);
        const again = setInterval(() => look(), 60_000);
        const back = () => look();
        document.addEventListener('visibilitychange', back);
        return () => {
            clearTimeout(first);
            clearInterval(again);
            document.removeEventListener('visibilitychange', back);
        };
    }, [key]);

    // An answer about other settings is only shown as an old one.
    return { ...seen, current: seen.key === key };
}

const does: Record<Decision['action'], { icon: Shape; now: string; would: string }> = {
    buy: { icon: 'buy', now: 'Buys', would: 'Would buy' },
    sell: { icon: 'sell', now: 'Sells', would: 'Would sell' },
    hold: { icon: 'shield', now: 'Keeps', would: 'Would keep' },
    wait: { icon: 'waiting', now: 'Does nothing', would: 'Would do nothing' },
};

export default function NextCheck({
    seen: { outlook, problem, current },
    buying,
    holding,
    changed,
    ready,
    at,
    children,
}: {
    seen: ReturnType<typeof useOutlook<Outlook>>;
    /** Whether it may buy, and whether it has anything to sell. */
    buying: boolean;
    holding: boolean;
    /** Whether these are settings that haven't been saved. */
    changed: boolean;
    /** False while something typed is missing or out of range. */
    ready: boolean;
    at: number | null;
    children?: ReactNode;
}) {
    const on = buying || holding;
    const real = (action: Decision['action']) => !changed && (action === 'buy' ? buying : on);
    return (
        <section className="panel" aria-labelledby="next-check" aria-busy={!current}>
            <div className="next-check">
                <h2 id="next-check">
                    <Icon shape="clock" />
                    Next check-in
                </h2>
                <p className="note" role="status">
                    {!ready
                        ? 'Finish the settings to see what they would do.'
                        : changed
                          ? `With your changes${outlook?.delayed ? '. They take more risk, so that part waits a day' : ', not saved yet'}.`
                          : on
                            ? `${at ? `About ${when(at, { hour: '2-digit', minute: '2-digit' })}. ` : ''}Prices may move before then.${buying ? '' : " It isn't buying."}`
                            : "It's off, so this is only what it would do."}
                </p>
                {problem && current && <Hitch role="alert">{problem}</Hitch>}
                {!outlook && !problem && <p>Looking at the prices…</p>}
                {outlook && (
                    <ul className={current && ready ? 'cards' : 'cards old'}>
                        {outlook.decisions.map(({ code, name, action, amount, reason, sums, checks }) => (
                            <li key={code} className={`card ${action}`} style={coinTone(code)}>
                                <Coin code={code} />
                                <b>{name}</b>
                                <p className="does">
                                    <Icon shape={does[action].icon} />
                                    {does[action][real(action) ? 'now' : 'would']} {amount}
                                </p>
                                {sums.length > 0 ? (
                                    <div>
                                        {sums.map((sum) => (
                                            <Compare key={sum.label} sum={sum} />
                                        ))}
                                    </div>
                                ) : (
                                    <p>{reason}</p>
                                )}
                                {checks.length > 0 && (
                                    <details>
                                        <Summary icon="choose">
                                            {checks.filter(({ ok, needed }) => ok && needed).length} of{' '}
                                            {checks.filter(({ needed }) => needed).length} checks
                                        </Summary>
                                        <ul className="checks">
                                            {checks.map(({ name, ok, detail, sum }) => (
                                                <li key={name}>
                                                    {sum ? (
                                                        <Compare sum={sum} ok={ok} />
                                                    ) : (
                                                        <>
                                                            <span>
                                                                <b>{name}</b>
                                                                <br />
                                                                {detail}.
                                                            </span>
                                                            <Icon shape={ok ? 'yes' : 'no'} />
                                                            <span className="sr-only">{ok ? 'Yes' : 'No'}</span>
                                                        </>
                                                    )}
                                                </li>
                                            ))}
                                        </ul>
                                    </details>
                                )}
                            </li>
                        ))}
                    </ul>
                )}
                {children}
            </div>
        </section>
    );
}
