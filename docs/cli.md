# Command line

Use sample files for the first run. Choose an output folder you can inspect. Run `quirehut-cli help` to see the commands in your installed version.

```sh
quirehut-cli compress --max 200KB scan.pdf -o out
quirehut-cli resize --width 600 --height 600 --mode cover photo.jpg -o out
quirehut-cli markdown README.md --contents -o out
quirehut-cli recognise scan.pdf -o out
quirehut-cli run --recipe recipe.json *.jpg -o out --dry-run
quirehut-cli help
```

## Compare and inspect files

Use synthetic files when testing. Review reports before sharing. Masking can leave identifying details, including IP addresses in some headers.

```sh
quirehut-cli compare old.docx new.docx
quirehut-cli har session.har         # print a masked local traffic report
quirehut-cli data --help            # compare two spreadsheets
quirehut-cli folders --help         # compare two folders
quirehut-cli rename --help          # rename many files, with a preview
```

## Inspect local test email

[Start Email Sandbox](tools.md#test-emails-locally) in QuireHut and keep it open. With the default local API port, run the following to list captured test messages.

```sh
quirehut-cli mail list
quirehut-cli mail --help
```

For a different port, use the command shown in **Connection setup**. The mailbox can contain private text. Use made-up data.

## Find the command

After installing the `.deb`, the command is ready to use. On other systems it stands beside the application:

| System | Path |
| --- | --- |
| Windows | `%LOCALAPPDATA%\QuireHut\quirehut-cli.exe` |
| Mac | `/Applications/QuireHut.app/Contents/MacOS/quirehut-cli` |

Results can be printed as JSON. Passwords are asked for, never taken as arguments.
