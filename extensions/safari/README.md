# Extensão Smartar para Safari (macOS)

Para empacotar esta extensão para o Safari no macOS:

```bash
xcrun safari-web-extension-converter /Users/igor.pompeo1/Documents/github-IBM/smartar/extensions/safari \
  --project-location /tmp/SmartarSafariExtension \
  --app-name "Smartar Bridge" \
  --bundle-identifier com.smartar.safari-bridge
```

Em seguida, habilite em **Safari → Ajustes → Extensões** (e marque *Permitir extensões não assinadas* no menu *Desenvolvedor* durante desenvolvimento).
