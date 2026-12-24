import { when } from '../format';
import { useSave } from '../markets';
import type { Watch } from './Desk';

export interface Idea {
    coin: string;
    title: string;
    detail: string;
    why: string;
    risk: string;
}

export interface Briefing {
    id: number;
    time: number;
    mood: 'calm' | 'rising' | 'falling' | 'jumpy' | null;
    headline: string;
    comment: string;
    ideas: Idea[];
    sentiment: { value: number; label: string } | null;
    problem: string | null;
}

/** After this long, prices have moved too far for an idea to be worth showing. */
const FRESH = 30 * 60;

const moods = { calm: 'Calm', rising: 'Rising', falling: 'Falling', jumpy: 'Jumpy' };
const signs = { calm: '≈', rising: '▲', falling: '▼', jumpy: '◆' };

export default function Briefings({
    watch: { commenting, canComment },
    briefings,
    canChange,
    onAsk,
    now = Date.now() / 1000,
}: {
    watch: Watch;
    briefings: Briefing[];
    canChange: boolean;
    onAsk: (question: string) => void;
    now?: number;
}) {
    const [unsaved, save] = useSave('/briefings');
    const good = briefings.filter((briefing) => !briefing.problem);
    const [latest, ...earlier] = good;
    const problem = briefings[0]?.problem;
    const fresh = latest && now - latest.time < FRESH;

    return (
        <section className="panel assistant" aria-label="Market assistant">
            <header>
                <h2>Market assistant</h2>
                {latest?.mood && (
                    <p className="mood">
                        <span aria-hidden="true">{signs[latest.mood]} </span>
                        {moods[latest.mood]}
                    </p>
                )}
            </header>
            {!canComment && !latest && (
                <p>Comments on the market will appear here once Kraken and Claude are both connected.</p>
            )}
            {canComment && !latest && !problem && (
                <p>
                    {commenting
                        ? 'The first comment will appear here in a minute or two.'
                        : 'Comments are paused, so nothing is being checked.'}
                </p>
            )}
            {problem && commenting && (
                <p role="status" className="hitch">
                    The last check didn&apos;t finish. {problem}
                </p>
            )}
            {latest && (
                <>
                    <h3>{latest.headline}</h3>
                    <p>{latest.comment}</p>
                    {fresh ? (
                        <Ideas ideas={latest.ideas} onAsk={onAsk} />
                    ) : (
                        <p className="hitch">
                            This is from {ago(now - latest.time)}, so any ideas in it are hidden.
                            {commenting && canComment && ' A new comment is on its way.'}
                        </p>
                    )}
                    {latest.sentiment && <Sentiment {...latest.sentiment} />}
                </>
            )}
            {earlier.length > 0 && (
                <details>
                    <summary>Earlier comments</summary>
                    <ol className="earlier">
                        {earlier.map((briefing) => (
                            <li key={briefing.id}>
                                <time>{clock(briefing.time)}</time>
                                <p>
                                    <b>{briefing.headline}</b> {briefing.comment}
                                </p>
                            </li>
                        ))}
                    </ol>
                </details>
            )}
            <footer>
                <p className="note">
                    {latest && `Written at ${clock(latest.time)}. `}
                    {commenting && canComment && 'It looks again about every 10 minutes while this page is open. '}
                    Claude, an AI, writes this from your account and market prices. It can be wrong, and it isn&apos;t
                    financial advice.
                </p>
                {unsaved && (
                    <p role="alert" className="hitch">
                        {unsaved}
                    </p>
                )}
                {canChange && canComment && (
                    <button className="quiet" onClick={() => save({ on: !commenting })}>
                        {commenting ? 'Pause comments' : 'Start comments'}
                    </button>
                )}
            </footer>
        </section>
    );
}

function Ideas({ ideas, onAsk }: { ideas: Idea[]; onAsk: (question: string) => void }) {
    if (!ideas.length) {
        return (
            <div className="nothing">
                <b>Nothing to do</b>
                <p>Leaving things as they are is a good answer, and the usual one.</p>
            </div>
        );
    }
    return (
        <>
            <ul className="ideas">
                {ideas.map((idea) => (
                    <li key={idea.title + idea.detail}>
                        <b>{idea.title}</b>
                        <p>{idea.detail}</p>
                        <p>
                            <b>Why:</b> {idea.why}
                        </p>
                        <p>
                            <b>What could go wrong:</b> {idea.risk}
                        </p>
                        <button className="quiet" onClick={() => onAsk(question(idea))}>
                            Ask about this
                        </button>
                    </li>
                ))}
            </ul>
            <p>
                These are only ideas, and there is no hurry. Breakwater can&apos;t place them. If you agree with one, do
                it yourself on{' '}
                <a href="https://pro.kraken.com/" target="_blank" rel="noreferrer">
                    Kraken
                </a>
                .
            </p>
        </>
    );
}

/** Credit has to sit right beside the figure. */
function Sentiment({ value, label }: { value: number; label: string }) {
    return (
        <div className="sentiment">
            <p>
                Mood of crypto traders: <b>{value} out of 100</b>, {label.toLowerCase()}
            </p>
            <div className="track" aria-hidden="true">
                <i style={{ left: `${value}%` }} />
            </div>
            <p className="note">
                0 is fear and 100 is greed. From the{' '}
                <a href="https://alternative.me/crypto/fear-and-greed-index/" target="_blank" rel="noreferrer">
                    Fear &amp; Greed Index by alternative.me
                </a>
                .
            </p>
        </div>
    );
}

export function question({ title, detail, why }: Idea) {
    return `Tell me more about this idea, and whether doing nothing is just as good: ${title}. ${detail} ${why}`.slice(
        0,
        1000,
    );
}

function clock(time: number) {
    const today = when(time, { dateStyle: 'short' }) === when(Date.now() / 1000, { dateStyle: 'short' });
    return when(time, {
        hour: '2-digit',
        minute: '2-digit',
        ...(!today && { day: 'numeric', month: 'long' }),
    });
}

function ago(seconds: number) {
    const minutes = Math.round(seconds / 60);
    if (minutes < 90) {
        return `${minutes} minutes ago`;
    }
    const hours = Math.round(minutes / 60);
    return hours < 36 ? `${hours} hours ago` : `${Math.round(hours / 24)} days ago`;
}
