import { useHttp } from '@inertiajs/react';
import { useEffect, useEffectEvent, useState } from 'react';

import { differences, type Choice, type Rules } from '../trading';
import { explain } from './Ask';
import Icon from './Icon';
import { Hitch } from './Problem';

/** What one buy could lose or make, in words from the server. Fees are included. */
export interface Plan {
    code: string;
    name: string;
    /** What it spends, and the price now. */
    amount: string;
    price: string;
    loss: { at: string; amount: string };
    /** Null when nothing says when to take a gain. */
    profit: { at: string; amount: string } | null;
    /** Percent below its best price at which it sells, when it follows the price up. */
    trail: number | null;
    /** How many sell triggers it takes, when one isn't enough. */
    together: number | null;
    breakEven: string;
}

/** The assistant's look. It suggests, and a person decides. */
export interface Advice {
    summary: string;
    rules: Rules | null;
    reasons: Record<string, string>;
}

interface Answer<T> {
    key: string;
    found: T | null;
    problem: string | null;
}

/** What these settings could lose or make, soon after they stop changing, and the assistant's look when asked. */
export function useProtection(rules: Rules | null) {
    const key = JSON.stringify(rules);
    const figures = useHttp<Record<string, never>, { plans: Plan[] }>({});
    const assistant = useHttp<Record<string, never>, Advice>({});
    const [plans, setPlans] = useState<Answer<Plan[]>>({ key: '', found: null, problem: null });
    const [advice, setAdvice] = useState<Answer<Advice>>({ key: '', found: null, problem: null });

    const failures = (fail: (problem: string) => boolean) => ({
        onError: (errors: Record<string, string>) => void fail(Object.values(errors)[0]),
        onHttpException: (response: { status: number; data: string }) => fail(explain(response.status, response.data)),
        onNetworkError: () => fail("The website can't be reached."),
    });
    const look = useEffectEvent(() => {
        figures.transform(() => ({ rules }) as unknown as Record<string, never>);
        // Every failure is already shown by the callbacks.
        figures
            .post('/settings/protection', {
                onSuccess: ({ plans }: { plans: Plan[] }) => setPlans({ key, found: plans, problem: null }),
                ...failures((problem) => {
                    setPlans({ key, found: null, problem });
                    return false;
                }),
            })
            .catch(() => {});
    });
    useEffect(() => {
        if (key === 'null') {
            return;
        }
        const timer = setTimeout(look, 600);
        return () => clearTimeout(timer);
    }, [key]);

    const ask = () => {
        assistant.transform(() => ({ rules }) as unknown as Record<string, never>);
        assistant
            .post('/settings/protection/advice', {
                onSuccess: (found: Advice) => setAdvice({ key, found, problem: null }),
                ...failures((problem) => {
                    setAdvice({ key, found: null, problem });
                    return false;
                }),
            })
            .catch(() => {});
    };

    return {
        plans: plans.key === key ? plans : null,
        advice: advice.key === key ? advice : null,
        /** Whether the assistant has been asked about exactly these settings. If it couldn't answer, that is said. */
        checked: advice.key === key,
        asking: assistant.processing,
        ask,
    };
}

export function ProtectionCheck({
    seen: { plans, advice, asking, ask },
    rules,
    coins,
    onFill,
    fill = 'Fill these in',
    canAsk = true,
}: {
    /** False where the form's own button asks. */
    canAsk?: boolean;
    seen: ReturnType<typeof useProtection>;
    rules: Rules;
    coins: Choice[];
    /** Without it, suggestions are only shown. */
    onFill?: (rules: Rules) => void;
    fill?: string;
}) {
    return (
        <div className="protections">
            {plans?.problem && <Hitch>{plans.problem}</Hitch>}
            {plans?.found && plans.found.length > 0 && <Protection plans={plans.found} />}
            {advice ? (
                <Advised advice={advice} rules={rules} coins={coins} onFill={onFill} fill={fill} />
            ) : (
                canAsk && (
                    <button type="button" className="quiet" disabled={asking} onClick={ask}>
                        <Icon shape="shield" />
                        {asking ? 'The assistant is checking…' : 'Check my protection'}
                    </button>
                )
            )}
        </div>
    );
}

export function Advised({
    advice: { found, problem },
    rules,
    coins,
    onFill,
    fill = 'Fill these in',
}: {
    advice: { found: Advice | null; problem: string | null };
    rules: Rules;
    coins: Choice[];
    onFill?: (rules: Rules) => void;
    fill?: string;
}) {
    if (!found) {
        return <Hitch role="alert">{problem} Check the figures above yourself.</Hitch>;
    }
    const better = found.rules;

    return (
        <section aria-label="The assistant's check" aria-live="polite">
            <p>
                <Icon shape="robot" />
                {found.summary}
            </p>
            {better && (
                <>
                    <ul className="changes">
                        {differences(rules, better, coins).map(({ key, text }) => (
                            <li key={key}>
                                {text}
                                {found.reasons[key] && <span className="note">{found.reasons[key]}</span>}
                            </li>
                        ))}
                    </ul>
                    {onFill && (
                        <button type="button" className="quiet" onClick={() => onFill(better)}>
                            <Icon shape="choose" />
                            {fill}
                        </button>
                    )}
                </>
            )}
        </section>
    );
}

/** An arrow and a word at the top of each column, so neither colour nor shape has to explain itself. */
export default function Protection({ plans }: { plans: Plan[] }) {
    return (
        <table className="protection">
            <caption className="note">What one order could make or lose, after fees</caption>
            <thead>
                <tr>
                    <th scope="col">Order</th>
                    <th scope="col" className="rose">
                        <Icon shape="rising" />
                        Profit
                    </th>
                    <th scope="col" className="fell">
                        <Icon shape="falling" />
                        Loss
                    </th>
                    <th scope="col">
                        <Icon shape="calm" />
                        Break even
                    </th>
                </tr>
            </thead>
            <tbody>
                {plans.map(({ code, name, amount, price, loss, profit, trail, together, breakEven }) => (
                    <tr key={code}>
                        <th scope="row">
                            {amount} {name}
                            <small>at {price}</small>
                        </th>
                        <td>
                            {profit ? (
                                <>
                                    <b className="rose">{profit.amount}</b>
                                    <small>at {profit.at}</small>
                                </>
                            ) : trail ? (
                                <small>Sells {trail}% below its best price</small>
                            ) : together ? (
                                <small>Sells when {together} triggers agree</small>
                            ) : (
                                <small>Not set</small>
                            )}
                        </td>
                        <td>
                            <b className="fell">{loss.amount}</b>
                            <small>at {loss.at}</small>
                        </td>
                        <td>
                            <small>{breakEven}</small>
                        </td>
                    </tr>
                ))}
            </tbody>
        </table>
    );
}
