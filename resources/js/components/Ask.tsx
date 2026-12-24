import { router, useHttp } from '@inertiajs/react';
import { useEffect, useRef, useState, type FormEvent } from 'react';

export interface Trade {
    id: string;
    text: string;
    real: boolean;
}

export interface Chat {
    conversation: string | null;
    messages: { id: number; mine: boolean; text: string }[];
    waiting: Trade[];
    problem: string | null;
}

const empty: Chat = { conversation: null, messages: [], waiting: [], problem: null };

const suggestions = [
    'How is my money doing?',
    "What has Bitcoin's price been doing?",
    'Explain my latest trade',
    'What can you help me with?',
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

export default function Ask({ canChange }: { canChange: boolean }) {
    const [open, setOpen] = useState(false);
    const [chat, setChat] = useState<Chat>(empty);
    const [question, setQuestion] = useState('');
    const [asked, setAsked] = useState<string | null>(null);
    const [answers, setAnswers] = useState<Record<string, boolean>>({});
    const http = useHttp<Record<string, never>, Chat>({});
    const box = useRef<HTMLTextAreaElement>(null);
    const button = useRef<HTMLButtonElement>(null);
    const panel = useRef<HTMLElement>(null);
    const end = useRef<HTMLDivElement>(null);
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
        send('/questions', { question: words, conversation: chat.conversation }, setChat, () => setQuestion(words));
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

    const show = () => {
        setOpen(true);
        if (!loaded.current) {
            loaded.current = true;
            http.get('/questions', { ...callbacks, onSuccess: setChat }).catch(() => {});
        }
    };

    const close = () => {
        setOpen(false);
        button.current?.focus();
    };

    useEffect(() => {
        if (open) {
            box.current?.focus();
        }
    }, [open]);

    useEffect(() => {
        end.current?.scrollIntoView({ block: 'end' });
    }, [open, chat, asked]);

    return (
        <>
            <button ref={button} className="button ask-button" aria-expanded={open} onClick={open ? close : show}>
                Ask a question
            </button>
            {open && (
                <section
                    ref={panel}
                    tabIndex={-1}
                    className="ask"
                    role="dialog"
                    aria-label="Ask a question"
                    onKeyDown={(event) => event.key === 'Escape' && close()}
                >
                    <header>
                        <h2>Ask</h2>
                        {chat.messages.length > 0 && !http.processing && (
                            <button
                                className="plain"
                                onClick={() => {
                                    setChat(empty);
                                    box.current?.focus();
                                }}
                            >
                                New chat
                            </button>
                        )}
                        <button className="plain" onClick={close}>
                            Close
                        </button>
                    </header>
                    <div className="talk" aria-live="polite">
                        <Conversation
                            chat={chat}
                            asked={asked}
                            busy={http.processing}
                            answers={answers}
                            canChange={canChange}
                            onAsk={ask}
                            onAnswer={answer}
                        />
                        <div ref={end} />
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
                            rows={2}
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
                            Ask
                        </button>
                    </form>
                </section>
            )}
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
                        Ask about your money, your trades or Bitcoin&apos;s price.
                        {canChange &&
                            ' You can also ask it to buy or sell with practice money. Nothing is traded until you press Yes.'}
                    </p>
                    <ul>
                        {suggestions.map((suggestion) => (
                            <li key={suggestion}>
                                <button className="plain" disabled={busy} onClick={() => onAsk(suggestion)}>
                                    {suggestion}
                                </button>
                            </li>
                        ))}
                    </ul>
                    <p className="note">
                        Answers come from Claude, an AI made by Anthropic. It sees your questions and the figures on
                        this website, including your Kraken account if it is connected. It can make mistakes, and it
                        isn&apos;t a financial adviser.
                    </p>
                </>
            )}
            {chat.messages.map(({ id, mine, text }) => (
                <p key={id} className={mine ? 'mine' : 'reply'}>
                    <span className="sr-only">{mine ? 'You asked: ' : 'Answer: '}</span>
                    {text}
                </p>
            ))}
            {asked && <p className="mine">{asked}</p>}
            {chat.waiting.map((trade) => (
                <div key={trade.id} role="alert" className={trade.real ? 'trade real' : 'trade'}>
                    <b className="kind">{trade.real ? 'Real money' : 'Practice money'}</b>
                    <p>{trade.text}</p>
                    {trade.id in answers ? (
                        <p className="note">You chose {answers[trade.id] ? 'Yes' : 'No'}. Answer the other one too.</p>
                    ) : (
                        <>
                            <button
                                className={trade.real ? 'button stop' : 'button'}
                                disabled={busy}
                                onClick={() => onAnswer(trade.id, true)}
                            >
                                {trade.real ? 'Yes, sell for real' : 'Yes, do it'}
                            </button>
                            <button className="plain keep" disabled={busy} onClick={() => onAnswer(trade.id, false)}>
                                {trade.real ? "No, don't sell" : 'No'}
                            </button>
                            <p className="note">Please press a button. Typing an answer cancels this.</p>
                        </>
                    )}
                </div>
            ))}
            {busy && <p className="note">Working on it. This can take a minute or two.</p>}
            {chat.problem && (
                <p role="alert" className="problem">
                    {chat.problem}
                </p>
            )}
        </>
    );
}
