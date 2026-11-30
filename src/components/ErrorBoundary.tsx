import React from "react";

interface State {
  hasError: boolean;
  message: string;
}

export class ErrorBoundary extends React.Component<
  { children: React.ReactNode },
  State
> {
  constructor(props: { children: React.ReactNode }) {
    super(props);
    this.state = { hasError: false, message: "" };
  }

  static getDerivedStateFromError(error: Error): State {
    return {
      hasError: true,
      message: error?.message || "Beklenmeyen arayüz hatası oluştu.",
    };
  }

  render() {
    if (this.state.hasError) {
      return (
        <div className="h-screen w-screen bg-[#0f1419] text-[#e6edf5] flex items-center justify-center p-6">
          <div className="max-w-md w-full bg-[#172029] border border-[#232f3d] rounded-lg p-6 space-y-4 text-center">
            <h2 className="text-base font-bold text-white">Arayüz Hatası Oluştu</h2>
            <p className="text-xs text-[#8ea3b8] font-mono break-all">
              {this.state.message}
            </p>
            <button
              type="button"
              onClick={() => window.location.reload()}
              className="px-4 py-2 rounded-md text-xs font-semibold steam-install-btn text-white cursor-pointer"
            >
              Arayüzü Yenile
            </button>
          </div>
        </div>
      );
    }
    return this.props.children;
  }
}
