import React, { useState } from 'react';
import { AlertCircle, Radio, Sparkles, Shield } from 'lucide-react';
import { useGatewayStore } from '../../../entities/gateway';
import { API_BASE_URL } from '../../../shared/api';

export const AuthPage: React.FC = () => {
  const [mode, setMode] = useState<'login' | 'register'>('login');
  const [username, setUsername] = useState('');
  const [displayName, setDisplayName] = useState('');
  const [password, setPassword] = useState('');
  const [localValidation, setLocalValidation] = useState<string | null>(null);

  const authLoading = useGatewayStore((s) => s.authLoading);
  const authError = useGatewayStore((s) => s.authError);
  const login = useGatewayStore((s) => s.login);
  const register = useGatewayStore((s) => s.register);
  const quickDemoLogin = useGatewayStore((s) => s.quickDemoLogin);
  const clearAuthError = useGatewayStore((s) => s.clearAuthError);

  const switchMode = (next: 'login' | 'register') => {
    setMode(next);
    setLocalValidation(null);
    clearAuthError();
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setLocalValidation(null);
    clearAuthError();

    const cleanUser = username.trim();
    if (cleanUser.length < 3) {
      setLocalValidation('O nome de usuário deve ter pelo menos 3 caracteres.');
      return;
    }
    if (!/^[a-zA-Z0-9_.-]+$/.test(cleanUser)) {
      setLocalValidation(
        'Use apenas letras, números, ponto (.), traço (-) ou sublinhado (_).'
      );
      return;
    }
    if (password.length < 4) {
      setLocalValidation('A senha deve ter pelo menos 4 caracteres.');
      return;
    }

    try {
      if (mode === 'login') {
        await login(cleanUser, password);
      } else {
        await register(cleanUser, password, displayName);
      }
    } catch {
      // Erro já tratado no estado da store
    }
  };

  const handleQuickDemo = async () => {
    setLocalValidation(null);
    clearAuthError();
    try {
      await quickDemoLogin();
    } catch {
      // Erro já refletido em authError
    }
  };

  const errorBanner = localValidation || authError;

  return (
    <div className="relative flex min-h-screen w-full items-center justify-center overflow-hidden bg-[#111214] px-4 py-8">
      {/* Gradientes atmosféricos sutis estilo Discord + Rust */}
      <div className="pointer-events-none absolute -left-32 -top-32 h-96 w-96 rounded-full bg-[#5865F2]/20 blur-[120px]" />
      <div className="pointer-events-none absolute -bottom-32 -right-24 h-96 w-96 rounded-full bg-[#f74c00]/15 blur-[130px]" />

      <div className="relative z-10 w-full max-w-[460px] rounded-xl border border-[#2b2d31] bg-[#1e1f22] p-8 shadow-2xl">
        {/* Cabeçalho e Identidade Rustcord */}
        <div className="mb-6 flex flex-col items-center text-center">
          <div className="mb-3 flex h-14 w-14 items-center justify-center rounded-2xl bg-[#5865F2] shadow-lg shadow-[#5865F2]/30">
            <Radio className="h-7 w-7 text-white" />
          </div>
          <h1 className="text-2xl font-bold tracking-tight text-white">
            {mode === 'login' ? 'Boas-vindas de volta!' : 'Criar uma conta'}
          </h1>
          <p className="mt-1 text-sm text-[#949ba4]">
            {mode === 'login'
              ? 'Estamos muito animados em te ver novamente no Rustcord!'
              : 'Chat em tempo real, Snowflakes 64-bit e Voz WebRTC em Rust.'}
          </p>
        </div>

        {/* Banner de erro */}
        {errorBanner && (
          <div className="mb-4 flex items-start gap-2.5 rounded-lg border border-[#f23f43]/40 bg-[#f23f43]/10 px-3.5 py-2.5 text-xs text-[#ffb4b6]">
            <AlertCircle className="mt-0.5 h-4 w-4 shrink-0 text-[#f23f43]" />
            <span className="selectable-text leading-relaxed">{errorBanner}</span>
          </div>
        )}

        <form onSubmit={handleSubmit} className="space-y-4">
          <div>
            <label className="mb-1.5 block text-[11px] font-bold uppercase tracking-wider text-[#b5bac1]">
              Nome de Usuário <span className="text-[#f23f43]">*</span>
            </label>
            <input
              type="text"
              autoComplete="username"
              value={username}
              onChange={(e) => setUsername(e.target.value)}
              placeholder="ex: ferris_crab"
              disabled={authLoading}
              className="w-full rounded-md border border-[#111214] bg-[#111214] px-3.5 py-2.5 text-sm text-[#dbdee1] placeholder-[#6d6f78] outline-none transition focus:border-[#5865F2]"
            />
          </div>

          {mode === 'register' && (
            <div>
              <label className="mb-1.5 block text-[11px] font-bold uppercase tracking-wider text-[#b5bac1]">
                Nome de Exibição{' '}
                <span className="font-normal normal-case text-[#949ba4]">
                  (opcional)
                </span>
              </label>
              <input
                type="text"
                value={displayName}
                onChange={(e) => setDisplayName(e.target.value)}
                placeholder="ex: Ferris the Rustacean"
                disabled={authLoading}
                className="w-full rounded-md border border-[#111214] bg-[#111214] px-3.5 py-2.5 text-sm text-[#dbdee1] placeholder-[#6d6f78] outline-none transition focus:border-[#5865F2]"
              />
            </div>
          )}

          <div>
            <label className="mb-1.5 block text-[11px] font-bold uppercase tracking-wider text-[#b5bac1]">
              Senha <span className="text-[#f23f43]">*</span>
            </label>
            <input
              type="password"
              autoComplete={
                mode === 'login' ? 'current-password' : 'new-password'
              }
              value={password}
              onChange={(e) => setPassword(e.target.value)}
              placeholder="••••••••"
              disabled={authLoading}
              className="w-full rounded-md border border-[#111214] bg-[#111214] px-3.5 py-2.5 text-sm text-[#dbdee1] placeholder-[#6d6f78] outline-none transition focus:border-[#5865F2]"
            />
          </div>

          <button
            type="submit"
            disabled={authLoading}
            className="mt-2 flex w-full items-center justify-center rounded-md bg-[#5865F2] py-2.5 text-sm font-semibold text-white transition hover:bg-[#4752C4] disabled:cursor-not-allowed disabled:opacity-60"
          >
            {authLoading
              ? 'Autenticando no servidor Rust...'
              : mode === 'login'
                ? 'Entrar'
                : 'Continuar e Criar Conta'}
          </button>
        </form>

        {/* Divisor + Conta Rápida de Demonstração */}
        <div className="my-5 flex items-center gap-3">
          <div className="h-px flex-1 bg-[#2b2d31]" />
          <span className="text-[11px] font-semibold uppercase tracking-wider text-[#6d6f78]">
            ou acesso instantâneo
          </span>
          <div className="h-px flex-1 bg-[#2b2d31]" />
        </div>

        <button
          type="button"
          disabled={authLoading}
          onClick={handleQuickDemo}
          className="flex w-full items-center justify-center gap-2 rounded-md border border-[#23a55a]/40 bg-[#23a55a]/15 py-2.5 text-xs font-semibold text-[#4ade80] transition hover:bg-[#23a55a]/25 disabled:cursor-not-allowed disabled:opacity-60"
        >
          <Sparkles className="h-4 w-4" />
          Entrar / Criar conta rápida de demonstração
        </button>

        {/* Alternador Login <-> Registro */}
        <div className="mt-5 text-center text-xs text-[#949ba4]">
          {mode === 'login' ? (
            <>
              Precisando de uma conta?{' '}
              <button
                type="button"
                onClick={() => switchMode('register')}
                className="font-semibold text-[#00a8fc] hover:underline"
              >
                Registre-se
              </button>
            </>
          ) : (
            <>
              Já tem uma conta?{' '}
              <button
                type="button"
                onClick={() => switchMode('login')}
                className="font-semibold text-[#00a8fc] hover:underline"
              >
                Entrar agora
              </button>
            </>
          )}
        </div>

        {/* Rodapé técnico */}
        <div className="mt-6 flex items-center justify-center gap-1.5 border-t border-[#2b2d31] pt-4 text-[11px] text-[#6d6f78]">
          <Shield className="h-3.5 w-3.5 text-[#5865F2]" />
          <span>Backend Rust Tokio/Axum:</span>
          <code className="selectable-text rounded bg-[#111214] px-1.5 py-0.5 text-[#949ba4]">
            {API_BASE_URL}
          </code>
        </div>
      </div>
    </div>
  );
};
