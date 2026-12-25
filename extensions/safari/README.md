# Extensão Asmonux.Assis para Safari (macOS)

Para empacotar esta extensão para o Safari no macOS:

```bash
xcrun safari-web-extension-converter ./extensions/safari \
  --project-location /tmp/AsmonuxAssisSafariExtension \
  --app-name "Asmonux.Assis Bridge" \
  --bundle-identifier com.asmonux.assis.safari-bridge
```

Em seguida, habilite em **Safari → Ajustes → Extensões** (e marque *Permitir extensões não assinadas* no menu *Desenvolvedor* durante desenvolvimento).
