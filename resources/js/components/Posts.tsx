import { when } from '../format';
import { usePolled } from '../markets';
import Icon from './Icon';
import Summary from './Summary';

export interface Post {
    id: string;
    time: number;
    name: string;
    username: string;
    picture: string | null;
    /** The whole text in order. X asks for it unaltered, with its links working. */
    parts: { text: string; link: string | null }[];
}

/** The server asks X every half hour. */
const EVERY = 300_000;
/** Posts listed before the rest are folded away. */
const NEWEST = 3;

export default function Posts({ coins, connected }: { coins: string[]; connected: boolean }) {
    const { data, problem } = usePolled<{ posts: Post[] }>(connected ? '/posts' : null, coins.join(), EVERY);

    return <PostList posts={data?.posts ?? null} connected={connected} failed={problem !== null} />;
}

export function PostList({ posts, connected, failed }: { posts: Post[] | null; connected: boolean; failed: boolean }) {
    return (
        <section className="panel posts" aria-label="Latest posts on X">
            <header>
                <h2>
                    <Icon shape="posts" />
                    Latest posts
                </h2>
                {posts && posts.length > 0 && <p className="note">From news sites. Not advice.</p>}
                <svg viewBox="0 0 24 24" className="x-logo" role="img" aria-label="X">
                    <path d="M18.901 1.153h3.68l-8.04 9.19L24 22.846h-7.406l-5.8-7.584-6.638 7.584H.474l8.6-9.83L0 1.154h7.594l5.243 6.932ZM17.61 20.644h2.039L6.486 3.24H4.298Z" />
                </svg>
            </header>
            {!connected && <p>News about your coins will appear here once X is connected.</p>}
            {connected && !posts && <p>{failed ? "X can't be reached just now." : 'Getting posts…'}</p>}
            {posts?.length === 0 && <p>Nothing about your coins this week.</p>}
            {posts && posts.length > 0 && (
                <>
                    <List posts={posts.slice(0, NEWEST)} />
                    {posts.length > NEWEST && (
                        <details>
                            <Summary icon="posts">More posts</Summary>
                            <List posts={posts.slice(NEWEST)} />
                        </details>
                    )}
                </>
            )}
        </section>
    );
}

function List({ posts }: { posts: Post[] }) {
    return (
        <ul>
            {posts.map(({ id, time, name, username, picture, parts }) => (
                <li key={id} className="post">
                    <Out to={`https://x.com/${username}`} className="author">
                        {picture ? (
                            <img
                                src={picture}
                                alt=""
                                width="24"
                                height="24"
                                loading="lazy"
                                referrerPolicy="no-referrer"
                            />
                        ) : (
                            <span className="no-picture">
                                <Icon shape="person" />
                            </span>
                        )}
                        <span>
                            <b>{name}</b>
                            <small>@{username}</small>
                        </span>
                    </Out>
                    <p>
                        {parts.map(({ text, link }, i) =>
                            link ? (
                                <Out key={i} to={link}>
                                    {text}
                                </Out>
                            ) : (
                                text
                            ),
                        )}
                    </p>
                    <Out to={`https://x.com/${username}/status/${id}`} className="permalink">
                        {when(time, { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' })} · View on X
                    </Out>
                </li>
            ))}
        </ul>
    );
}

function Out({ to, ...rest }: { to: string; className?: string; children: React.ReactNode }) {
    return <a href={to} target="_blank" rel="noreferrer nofollow" {...rest} />;
}
