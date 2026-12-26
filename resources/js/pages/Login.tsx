import { useForm } from '@inertiajs/react';

import { palette } from '../colours';
import Brand from '../components/Brand';
import Icon from '../components/Icon';
import Problem from '../components/Problem';

export default function Login() {
    const form = useForm({ email: '', password: '', remember: true });

    return (
        <main className="page door" style={palette()}>
            <div className="panel">
                <Brand />
                <h1>Welcome back</h1>
                <form
                    onSubmit={(event) => {
                        event.preventDefault();
                        form.post('/login', { onFinish: () => form.reset('password') });
                    }}
                >
                    {form.errors.email && <Problem>{form.errors.email}</Problem>}
                    <label>
                        <Icon shape="email" />
                        Email
                        <input
                            type="email"
                            name="email"
                            autoComplete="username"
                            required
                            value={form.data.email}
                            onChange={(event) => form.setData('email', event.target.value)}
                        />
                    </label>
                    <label>
                        <Icon shape="locked" />
                        Password
                        <input
                            type="password"
                            name="password"
                            autoComplete="current-password"
                            required
                            value={form.data.password}
                            onChange={(event) => form.setData('password', event.target.value)}
                        />
                    </label>
                    <label className="tick">
                        <input
                            type="checkbox"
                            checked={form.data.remember}
                            onChange={(event) => form.setData('remember', event.target.checked)}
                        />
                        Keep me signed in
                    </label>
                    <button className="button" disabled={form.processing}>
                        <Icon shape="signIn" />
                        {form.processing ? 'Signing in…' : 'Sign in'}
                    </button>
                </form>
            </div>
        </main>
    );
}
