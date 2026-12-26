import type { Finding } from '../trading';
import Icon from './Icon';

/** What to know about some settings before using them. The server finds it all but `same`. */
export default function Warnings({
    findings,
    same,
    breakEven,
}: {
    findings: Finding[];
    /** Another strategy that trades exactly like this one. */
    same?: string;
    /** How far a price must rise to cover the fees, such as "1.6%". */
    breakEven?: string;
}) {
    return (
        <div className="warnings" aria-live="polite">
            {(findings.length > 0 || same) && (
                <ul>
                    {findings.map(({ level, field, message }) => (
                        <li key={field + message} className="hitch">
                            <Icon shape={level === 'refuse' ? 'problem' : 'warning'} />
                            <span>{message}</span>
                        </li>
                    ))}
                    {same && (
                        <li className="hitch">
                            <Icon shape="copy" />
                            <span>This buys and sells at exactly the same times as your strategy “{same}”.</span>
                        </li>
                    )}
                </ul>
            )}
            {breakEven && (
                <p className="note">
                    After buying, the price must rise about {breakEven} just to cover the fees. Nothing here can tell
                    you whether you will make money.
                </p>
            )}
        </div>
    );
}
