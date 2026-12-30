import { router } from '@inertiajs/react';

import { useAction } from '../action';
import { when } from '../format';
import { differences, type Choice, type Difference, type Rules } from '../trading';
import Icon from './Icon';
import Problem from './Problem';

/** Riskier settings that haven't started yet, and the way to stop them. */
export default function StartsLater({
    bot,
    rules,
    waiting,
    coins,
    canChange,
}: {
    bot: number;
    /** The ones in force until then. */
    rules: Rules;
    waiting: { rules: Rules; at: number };
    coins: Choice[];
    canChange: boolean;
}) {
    const { busy, problem, options } = useAction();

    return (
        <section className="waiting" aria-label="Settings that start later">
            <h3>
                <Icon shape="waiting" />
                Starts {when(waiting.at, { weekday: 'long', hour: '2-digit', minute: '2-digit' })}
            </h3>
            <Changes changes={differences(rules, waiting.rules, coins)} />
            {problem && <Problem>{problem}</Problem>}
            {canChange && (
                <button
                    type="button"
                    className="plain"
                    disabled={busy}
                    onClick={() => router.delete(`/settings/trading/waiting?bot=${bot}`, options)}
                >
                    <Icon shape="undo" />
                    Cancel these
                </button>
            )}
            <p className="note">
                Until then it uses the settings from before.{!rules.coins.length && ' It buys nothing.'} Cancelling
                keeps anything that is safer already.
            </p>
        </section>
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
