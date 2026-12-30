import type { useWarning } from '../warning';
import Problem from './Problem';

/** The warning that some settings lost money on past prices, and the box to tick to use them anyway. */
export default function LostBefore({
    warning: { warned, agreed, agree },
    not,
    anyway,
}: {
    warning: ReturnType<typeof useWarning>;
    /** What hasn't happened yet, such as "Not saved yet". */
    not: string;
    /** What ticking the box allows, such as "save it". */
    anyway: string;
}) {
    if (!warned) {
        return null;
    }

    return (
        <div className="lost-before">
            <Problem>
                {not}. {warned}
                {!agreed && ` Tick the box to ${anyway} anyway.`}
            </Problem>
            <label>
                <input type="checkbox" required checked={agreed} onChange={(event) => agree(event.target.checked)} />I
                know this lost money on past prices
            </label>
        </div>
    );
}
