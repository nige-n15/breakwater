import { Link, router, useHttp } from '@inertiajs/react';
import { Fragment, useEffect, useRef, useState, type FormEvent, type ReactNode } from 'react';

import Icon, { type Shape } from './Icon';
import Problem from './Problem';

export interface Trade {
    id: string;
    text: string;
    real: boolean;
}

interface Source {
    title: string;
    url: string;
}

export interface Chat {
    conversation: string | null;
    /**
     * A warning comes from the server after a real order, never from the assistant. `suggested` means it has put
     * settings on the first bot's page.
     */
    messages: {
        id: number;
        mine: boolean;
        text: string;
        warning?: boolean;
        sources?: Source[];
        suggested?: boolean;
    }[];
    waiting: Trade[];
    problem: string | null;
}

/** A question another part of the page wants to ask. A new object opens the panel again. */
export interface Draft {
    text: string;
}

const empty: Chat = { conversation: null, messages: [], waiting: [], problem: null };

export const helpChoosing = 'Help me choose my trading settings';

const suggestions: [Shape, string][] = [
    ['real', 'How is my money doing?'],
    ['chart', "What has Bitcoin's price been doing?"],
    ['posts', 'Is there any news about Bitcoin?'],
    ['receipt', 'Explain my latest trade'],
    ['settings', helpChoosing],
    ['help', 'What can you help me with?'],
];

/** The server's own words when it sent some, otherwise plain ones. */
export function explain(status: number, body: string) {
    if (status === 401 || status === 419) {
        return 'You have been signed out. Refresh the page and sign in again.';
    }
    try {
        const { message } = JSON.parse(body) as { message?: string };
        if (message && message !== 'Server Error') {
            return message;
        }
    } catch {
        // Not JSON, so there is nothing worth showing.
    }
    return 'Something went wrong. Please try again in a few minutes.';
}

export default function Ask({
    canChange,
    draft = null,
    children,
}: {
    canChange: boolean;
    draft?: Draft | null;
    /** Goes beside the button. */
    children?: ReactNode;
}) {
    const [open, setOpen] = useState(false);
    const [chat, setChat] = useState<Chat>(empty);
    const [question, setQuestion] = useState('');
    const [asked, setAsked] = useState<string | null>(null);
    const [answers, setAnswers] = useState<Record<string, boolean>>({});
    const http = useHttp<Record<string, never>, Chat>({});
    const box = useRef<HTMLTextAreaElement>(null);
    const button = useRef<HTMLButtonElement>(null);
    const panel = useRef<HTMLElement>(null);
    const talk = useRef<HTMLDivElement>(null);
    const loaded = useRef(false);

    const fail = (problem: string) => setChat((chat) => ({ ...chat, problem }));
    const callbacks = {
        onHttpException: (response: { status: number; data: string }) => {
            fail(explain(response.status, response.data));
            return false;
        },
        onNetworkError: () => {
            fail("The website can't be reached. If you had just pressed Yes, look at your trades before trying again.");
            return false;
        },
        onError: (errors: Record<string, string>) => fail(Object.values(errors)[0] ?? 'Please try again.'),
    };

    const send = (url: string, data: object, done: (chat: Chat) => void, failed?: () => void) => {
        let answered = false;
        const onSuccess = (chat: Chat) => {
            answered = true;
            done(chat);
        };
        const onFinish = () => {
            setAsked(null);
            if (!answered) {
                failed?.();
            }
        };
        // The pressed button is about to go. Without this, Escape and Tab stop working in the panel.
        if (document.activeElement !== box.current) {
            panel.current?.focus();
        }
        http.transform(() => data as Record<string, never>);
        // Every failure is already shown by the callbacks above.
        http.post(url, { ...callbacks, onSuccess, onFinish }).catch(() => {});
    };

    const ask = (text: string) => {
        const words = text.trim();
        if (!words || http.processing) {
            return;
        }
        setAsked(words);
        setQuestion('');
        setAnswers({});
        setChat({ ...chat, waiting: [], problem: null });
        const done = (chat: Chat) => {
            setChat(chat);
            if (chat.messages.at(-1)?.suggested) {
                router.reload();
            }
        };
        send('/questions', { question: words, conversation: chat.conversation }, done, () => setQuestion(words));
    };

    const answer = (id: string, yes: boolean) => {
        const all = { ...answers, [id]: yes };
        setAnswers(all);
        if (chat.waiting.some((trade) => !(trade.id in all))) {
            return;
        }
        setChat({ ...chat, waiting: [], problem: null });
        setAnswers({});
        send(`/questions/${chat.conversation}/approvals`, { answers: all }, (chat) => {
            setChat(chat);
            router.reload();
        });
    };

    const load = () => {
        if (!loaded.current) {
            loaded.current = true;
            http.get('/questions', { ...callbacks, onSuccess: setChat }).catch(() => {});
        }
    };

    // Filled in but not sent, so the person can change it first.
    const [filled, setFilled] = useState<Draft | null>(null);
    if (draft && draft !== filled) {
        setFilled(draft);
        setQuestion(draft.text);
        setOpen(true);
    }

    const close = () => {
        setOpen(false);
        button.current?.focus();
    };

    useEffect(() => {
        if (open) {
            load();
            // The panel is still off the side of the screen, and the page must not move to show it.
            box.current?.focus({ preventScroll: true });
        }
    }, [open, filled]);

    useEffect(() => {
        talk.current?.scrollTo({ top: talk.current.scrollHeight });
    }, [open, chat, asked]);

    return (
        <>
            <div className="foot">
                <button
                    ref={button}
                    className="ask-button"
                    aria-expanded={open}
                    onClick={open ? close : () => setOpen(true)}
                >
                    <Icon shape="talk" />
                    Ask<span className="question-label"> a question</span>
                </button>
                {children}
            </div>
            {/* Always there, so it can slide out as well as in. */}
            <section
                ref={panel}
                inert={!open}
                tabIndex={-1}
                className="ask"
                role="dialog"
                aria-label="Ask a question"
                onKeyDown={(event) => event.key === 'Escape' && close()}
            >
                <header>
                    <h2>
                        <Icon shape="talk" />
                        Ask
                    </h2>
                    {chat.messages.length > 0 && !http.processing && (
                        <button
                            className="plain"
                            onClick={() => {
                                setChat(empty);
                                box.current?.focus();
                            }}
                        >
                            <Icon shape="newChat" />
                            New chat
                        </button>
                    )}
                    <button className="plain" onClick={close}>
                        <Icon shape="no" />
                        Close
                    </button>
                </header>
                <div ref={talk} className="talk" aria-live="polite">
                    <Conversation
                        chat={chat}
                        asked={asked}
                        busy={http.processing}
                        answers={answers}
                        canChange={canChange}
                        onAsk={ask}
                        onAnswer={answer}
                    />
                </div>
                <form
                    onSubmit={(event: FormEvent) => {
                        event.preventDefault();
                        ask(question);
                    }}
                >
                    <label htmlFor="question">Your question</label>
                    <textarea
                        id="question"
                        ref={box}
                        rows={question.length > 80 ? 6 : 2}
                        maxLength={1000}
                        value={question}
                        onChange={(event) => setQuestion(event.target.value)}
                        onKeyDown={(event) => {
                            if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) {
                                event.preventDefault();
                                ask(question);
                            }
                        }}
                    />
                    <button className="button" disabled={http.processing || !question.trim()}>
                        <Icon shape="send" />
                        Ask
                    </button>
                </form>
            </section>
        </>
    );
}

export function Conversation({
    chat,
    asked,
    busy,
    answers,
    canChange,
    onAsk,
    onAnswer,
}: {
    chat: Chat;
    asked: string | null;
    busy: boolean;
    answers: Record<string, boolean>;
    canChange: boolean;
    onAsk: (question: string) => void;
    onAnswer: (id: string, yes: boolean) => void;
}) {
    return (
        <>
            {!chat.messages.length && !asked && (
                <>
                    <p>
                        {canChange
                            ? 'Ask a question, or ask it to trade with practice money. Nothing is traded until you press Yes.'
                            : 'Ask about your money, trades or prices.'}
                    </p>
                    <ul>
                        {suggestions.map(([icon, suggestion]) => (
                            <li key={suggestion}>
                                <button className="plain" disabled={busy} onClick={() => onAsk(suggestion)}>
                                    <Icon shape={icon} />
                                    {suggestion}
                                </button>
                            </li>
                        ))}
                    </ul>
                    <p className="note">
                        Your questions and Kraken figures go to Claude, an AI made by Anthropic. It can be wrong and
                        isn&apos;t a financial adviser.
                    </p>
                </>
            )}
            {chat.messages.map(({ id, mine, text, warning, sources, suggested }) =>
                warning ? (
                    <CheckOnKraken key={id} text={text} />
                ) : (
                    <Fragment key={id}>
                        <p className={mine ? 'mine' : 'reply'}>
                            <span className="sr-only">{mine ? 'You asked: ' : 'Answer: '}</span>
                            {text}
                        </p>
                        {!!sources?.length && <Sources list={sources} />}
                        {suggested && (
                            <Link className="quiet" href="/settings/live-bots/1">
                                <Icon shape="settings" />
                                Look at the settings
                            </Link>
                        )}
                    </Fragment>
                ),
            )}
            {asked && <p className="mine">{asked}</p>}
            {chat.waiting.map((trade) => (
                <div key={trade.id} role="alert" className={trade.real ? 'trade real' : 'trade'}>
                    <b className={trade.real ? 'money real' : 'money'}>
                        <Icon shape={trade.real ? 'real' : 'practice'} />
                        {trade.real ? 'Real money' : 'Practice money'}
                    </b>
                    <p>{trade.text}</p>
                    {trade.id in answers ? (
                        <p className="note">You chose {answers[trade.id] ? 'Yes' : 'No'}. Answer the other one too.</p>
                    ) : (
                        <>
                            <div className="actions">
                                <button
                                    className={trade.real ? 'button stop' : 'button'}
                                    disabled={busy}
                                    onClick={() => onAnswer(trade.id, true)}
                                >
                                    <Icon shape="yes" />
                                    {trade.real ? 'Yes, for real' : 'Yes, do it'}
                                </button>
                                <button className="plain" disabled={busy} onClick={() => onAnswer(trade.id, false)}>
                                    <Icon shape="no" />
                                    {trade.real ? 'No, leave it' : 'No'}
                                </button>
                            </div>
                            <p className="note">Please press a button. Typing an answer cancels this.</p>
                        </>
                    )}
                </div>
            ))}
            {busy && (
                <p className="note working">
                    <Icon shape="busy" />
                    Working on it. This can take a minute.
                </p>
            )}
            {chat.problem && <Problem>{chat.problem}</Problem>}
        </>
    );
}

function Sources({ list }: { list: Source[] }) {
    return (
        <div className="sources">
            <b>
                <Icon shape="posts" />
                Where this came from
            </b>
            <ul>
                {list.map(({ title, url }) => {
                    const site = new URL(url).hostname.replace(/^www\./, '');
                    return (
                        <li key={url}>
                            <a href={url} target="_blank" rel="noreferrer">
                                {title || site}
                            </a>
                            {title && <span className="note"> {site}</span>}
                        </li>
                    );
                })}
            </ul>
        </div>
    );
}

/** Follows every real order. The assistant and this website can both be wrong. */
function CheckOnKraken({ text }: { text: string }) {
    return (
        <div role="alert" className="check">
            <b>
                <Icon shape="warning" />
                Warning
            </b>
            <p>{text}</p>
            <a className="button stop" href="https://pro.kraken.com/" target="_blank" rel="noreferrer">
                <Icon shape="out" />
                Open Kraken
            </a>
        </div>
    );
}
