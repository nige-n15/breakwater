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
            {plans?.found?.map((plan) => (
                <Protection key={plan.code} plan={plan} />
            ))}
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

/** An arrow and a word each way, so neither colour nor shape has to explain itself. */
export default function Protection({ plan }: { plan: Plan }) {
    const { name, amount, price, loss, profit, trail, together, breakEven } = plan;

    return (
        <section className="protection" aria-label={`${name}, profit and loss`}>
            <p>
                <b>{amount}</b> of {name} at {price}
            </p>
            <dl>
                <div>
                    <dt className="rose">
                        <Icon shape="rising" />
                        Profit
                    </dt>
                    <dd>
                        {profit ? (
                            <>
                                <b className="rose">{profit.amount}</b> if it rises to {profit.at}
                            </>
                        ) : trail ? (
                            `No fixed target. It follows the price up, and sells after a fall of ${trail}%.`
                        ) : together ? (
                            `No fixed target. It sells when ${together} of its sell triggers are met together.`
                        ) : (
                            'Not set.'
                        )}
                    </dd>
                </div>
                <div>
                    <dt className="fell">
                        <Icon shape="falling" />
                        Loss
                    </dt>
                    <dd>
                        <b className="fell">{loss.amount}</b> if it falls to {loss.at}. A sudden drop can lose more
                    </dd>
                </div>
                <div>
                    <dt>
                        <Icon shape="calm" />
                        Break even
                    </dt>
                    <dd>At {breakEven}</dd>
                </div>
            </dl>
            <p className="note">Fees are included.</p>
        </section>
    );
}
