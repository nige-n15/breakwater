import { when } from '../format';
import { type Quote, useSave } from '../markets';
import type { Watch } from './Desk';
import Icon from './Icon';
import { Hitch } from './Problem';
import Summary from './Summary';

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

export default function Briefings({
    watch: { commenting, canComment },
    briefings,
    quotes,
    canChange,
    onAsk,
    now = Date.now() / 1000,
}: {
    watch: Watch;
    briefings: Briefing[];
    quotes: Quote[] | null;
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
                <h2>
                    <Icon shape="robot" />
                    Market assistant
                </h2>
                {latest?.mood && (
                    <p className="mood">
                        <Icon shape={latest.mood} />
                        {moods[latest.mood]}
                    </p>
                )}
            </header>
            {!canComment && !latest && <p>Comments will appear here once Kraken and Claude are connected.</p>}
            {canComment && !latest && !problem && (
                <p>{commenting ? 'The first comment will appear here in a minute or two.' : 'Comments are paused.'}</p>
            )}
            {problem && commenting && <Hitch role="status">The last check didn&apos;t finish. {problem}</Hitch>}
            {latest && (
                <>
                    <h3>{latest.headline}</h3>
                    <p>{latest.comment}</p>
                    {fresh ? (
                        <Ideas ideas={latest.ideas} onAsk={onAsk} />
                    ) : (
                        <Hitch>
                            Written {ago(now - latest.time)}, so any ideas are hidden.
                            {commenting && canComment && ' A new comment is on its way.'}
                        </Hitch>
                    )}
                </>
            )}
            {quotes && <CheckWith quotes={quotes} />}
            {latest?.sentiment && <Sentiment {...latest.sentiment} />}
            {earlier.length > 0 && (
                <details>
                    <Summary icon="history">Earlier comments</Summary>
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
                    {latest && `${clock(latest.time)}. `}
                    By Claude, an AI. It can be wrong, and it isn&apos;t financial advice.
                </p>
                {unsaved && <Hitch role="alert">{unsaved}</Hitch>}
                {canChange && canComment && (
                    <button className="quiet" onClick={() => save({ on: !commenting })}>
                        <Icon shape={commenting ? 'pause' : 'play'} />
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
            <p className="nothing">
                <Icon shape="done" />
                Nothing to do
            </p>
        );
    }
    return (
        <>
            <ul className="ideas">
                {ideas.map((idea) => (
                    <li key={idea.title + idea.detail}>
                        <b>
                            <Icon shape="idea" />
                            {idea.title}
                        </b>
                        <p>{idea.detail}</p>
                        <p>
                            <b>
                                <Icon shape="help" />
                                Why:
                            </b>{' '}
                            {idea.why}
                        </p>
                        <p>
                            <b>
                                <Icon shape="warning" />
                                Risk:
                            </b>{' '}
                            {idea.risk}
                        </p>
                        <button className="quiet" onClick={() => onAsk(question(idea))}>
                            <Icon shape="talk" />
                            Ask about this
                        </button>
                    </li>
                ))}
            </ul>
            <p>
                Breakwater can&apos;t place these. If you agree with one, use{' '}
                <a href="https://pro.kraken.com/" target="_blank" rel="noreferrer">
                    Kraken
                </a>
                .
            </p>
        </>
    );
}

const others = [
    { name: 'Grok', address: 'https://grok.com/?q=' },
    { name: 'ChatGPT', address: 'https://chatgpt.com/?hints=search&q=' },
];

/** Unlike the comments above it, these can see the news. */
function CheckWith({ quotes }: { quotes: Quote[] }) {
    return (
        <div className="check-with">
            <span aria-hidden="true">Check with</span>
            {others.map(({ name, address }) => (
                <a
                    key={name}
                    className="quiet"
                    href={address + encodeURIComponent(newsQuestion(quotes))}
                    target="_blank"
                    rel="noreferrer"
                >
                    <Icon shape="out" />
                    <span className="sr-only">Check with </span>
                    {name}
                </a>
            ))}
            <p className="note">Your account isn&apos;t mentioned.</p>
        </div>
    );
}

/** Goes to another company in a web address, so it holds only coin names and public prices. */
export function newsQuestion(quotes: Quote[]) {
    const moves = quotes.flatMap(({ name, change }) => {
        if (change === null) {
            return [];
        }
        const size = Math.abs(change).toFixed(1);
        return `${name} (${size === '0.0' ? 'level' : `${change > 0 ? 'up' : 'down'} ${size}%`} today)`;
    });
    const coins = moves.length ? new Intl.ListFormat('en-GB').format(moves) : 'the main cryptocurrencies';

    return `Has any important news affected ${coins}? I hold for the long term and try not to trade on emotion. Is there a good reason to do anything today, or is doing nothing just as good? Please check the latest news, answer in a few plain sentences with your sources, and say what is uncertain.`;
}

/** Credit has to sit right beside the figure. */
function Sentiment({ value, label }: { value: number; label: string }) {
    return (
        <div className="sentiment">
            <p>
                <a
                    className="plain"
                    href="https://alternative.me/crypto/fear-and-greed-index/"
                    target="_blank"
                    rel="noreferrer"
                >
                    <Icon shape="gauge" />
                    Fear &amp; Greed Index
                </a>
                <b>
                    {value}, {label.toLowerCase()}
                </b>
            </p>
            <div className="track" aria-hidden="true">
                <i style={{ left: `${value}%` }} />
            </div>
            <p className="note">
                <span>0 is fear</span>
                <span>alternative.me</span>
                <span>100 is greed</span>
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
