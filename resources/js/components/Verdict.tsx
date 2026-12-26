import { date } from '../format';
import Icon, { type Shape } from './Icon';
import { gain, money, type Past } from './PastPrices';

export type Answer = 'lost_money' | 'not_enough_evidence' | 'fragile' | 'held_up';

/** Every figure the server sends about past prices, as in src/trading/verdict.rs. Pounds are scaled by 10^8. */
export interface Verdict {
    answer: Answer;
    /** The answer and why, in words written by the server. */
    summary: string;
    reasons: string[];
    past: Past;
    /** What ordinary luck could have made of the same trades. Null with too few of them. */
    likely: [number, number] | null;
    tries: number;
    /** Null unless it made money over enough trades. */
    checks: Checks | null;
}

export interface Checks {
    made_if_dearer: number;
    nudged: number;
    nudged_good: number;
    better_than_random: number | null;
    sure: number;
    best_year: number;
    from_best_trade: number | null;
    from_best_year: number | null;
}

/** None of these is a tick. The best answer is still only an absence of problems. */
const shapes: Record<Answer, Shape> = {
    lost_money: 'falling',
    not_enough_evidence: 'help',
    fragile: 'warning',
    held_up: 'history',
};

const either = (amount: number) => (amount < 0 ? `losing ${money(amount)}` : `making ${money(amount)}`);

export default function VerdictOnPast({ verdict }: { verdict: Verdict }) {
    const { answer, summary, reasons, past, likely, tries } = verdict;
    const facts = [
        ['After fees', gain(past.made)],
        ['Down at worst', money(past.worst_fall)],
        ['Finished trades', `${past.trades}, ${past.good} with a gain`],
        ...(likely ? [['With other luck', `Anything from ${either(likely[0])} to ${either(likely[1])}`]] : []),
        ['Versions you have tried', String(tries)],
    ];

    return (
        <section className="past" aria-labelledby="verdict">
            <h3 id="verdict">
                <Icon shape={shapes[answer]} />
                {summary}
            </h3>
            <p className="note">
                Tried on prices from {date(past.from)} to {date(past.to - 1)}.
            </p>
            <ul className="reasons">
                {reasons.map((reason) => (
                    <li key={reason}>{reason}</li>
                ))}
            </ul>
            <ul className="cards">
                {facts.map(([name, value]) => (
                    <li key={name} className="card">
                        <p>{name}</p>
                        <p>{value}</p>
                    </li>
                ))}
            </ul>
            <p className="note">
                Past prices can&apos;t show what comes next. The more versions you try, the likelier one looks good by
                luck.
            </p>
        </section>
    );
}
