import { useHttp } from '@inertiajs/react';
import { useRef, useState } from 'react';

import { explain } from './Ask';
import Icon from './Icon';
import Problem from './Problem';

export interface Painted {
    title: string;
    prose: string;
    prompt: string;
    /** A `data:` address. The server doesn't keep it. */
    image: string;
}

/** A picture of the market's mood. Only for fun. */
export default function Picture() {
    const [open, setOpen] = useState(false);
    const [picture, setPicture] = useState<Painted | null>(null);
    const [problem, setProblem] = useState<string | null>(null);
    const http = useHttp<Record<string, never>, Painted>({});
    const button = useRef<HTMLButtonElement>(null);
    const panel = useRef<HTMLElement>(null);

    const paint = () => {
        setProblem(null);
        // The pressed button is about to go. Without this, Escape and Tab stop working in the panel.
        panel.current?.focus({ preventScroll: true });
        http.post('/pictures', {
            onSuccess: setPicture,
            onHttpException: (response: { status: number; data: string }) => {
                setProblem(
                    response.status === 429
                        ? "That's enough pictures for now. Please try again later."
                        : explain(response.status, response.data),
                );
                return false;
            },
            onNetworkError: () => {
                setProblem("The website can't be reached. Please try again.");
                return false;
            },
        }).catch(() => {});
    };

    const close = () => {
        setOpen(false);
        button.current?.focus();
    };

    return (
        <>
            <button
                ref={button}
                className="paint-button"
                aria-expanded={open}
                onClick={() => {
                    if (open) {
                        close();
                        return;
                    }
                    setOpen(true);
                    // Each one costs money, so opening the panel again shows the last one.
                    if (!picture && !http.processing) {
                        paint();
                    }
                }}
            >
                <Icon shape="palette" />
                Paint
            </button>
            <section
                ref={panel}
                inert={!open}
                tabIndex={-1}
                className="ask"
                role="dialog"
                aria-label="Today's market as a picture"
                onKeyDown={(event) => event.key === 'Escape' && close()}
            >
                <header>
                    <h2>
                        <Icon shape="palette" />
                        Today as a picture
                    </h2>
                    <button className="plain" onClick={close}>
                        <Icon shape="no" />
                        Close
                    </button>
                </header>
                <div className="talk" aria-live="polite">
                    <Canvas picture={picture} busy={http.processing} problem={problem} onPaint={paint} />
                </div>
            </section>
        </>
    );
}

export function Canvas({
    picture,
    busy,
    problem,
    onPaint,
}: {
    picture: Painted | null;
    busy: boolean;
    problem: string | null;
    onPaint: () => void;
}) {
    return (
        <>
            {busy && (
                <p className="note working">
                    <Icon shape="busy" />
                    Painting. This can take a minute.
                </p>
            )}
            {problem && <Problem>{problem}</Problem>}
            {picture && (
                <figure className="painting">
                    <img src={picture.image} alt={picture.prompt} />
                    <figcaption>
                        <h3>{picture.title}</h3>
                        <p>{picture.prose}</p>
                    </figcaption>
                </figure>
            )}
            {!busy && (
                <div className="actions">
                    <button className="button" onClick={onPaint}>
                        <Icon shape="palette" />
                        {picture ? 'Paint another' : 'Try again'}
                    </button>
                    {picture && (
                        <a
                            className="quiet"
                            href={picture.image}
                            download={`breakwater-picture.${type(picture.image)}`}
                        >
                            <Icon shape="save" />
                            Save it
                        </a>
                    )}
                </div>
            )}
            <p className="note">
                Just for fun, and not advice. Claude writes it from today&apos;s prices and the Fear &amp; Greed Index,
                and Grok paints it. Neither is told what you own. It isn&apos;t kept unless you save it.
            </p>
        </>
    );
}

const type = (image: string) => (image.startsWith('data:image/png') ? 'png' : 'jpg');
