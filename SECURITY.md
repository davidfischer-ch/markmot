# Security

markmot often formats text written by strangers, in a pipeline or inside a web site.
Please report privately:

* a text that crashes the process, or makes it use far too much memory;
* a text of 1 MB that takes more than ten seconds;
* a file changed that you did not ask markmot to format;
* a page whose file permissions let more people open it after markmot has formatted it;
* a settings file read from outside the repository;
* a program that the VS Code extension runs from a folder you do not trust.

If markmot refuses a text and keeps running, it is an ordinary bug, even when the message mentions a
panic. Open an issue for it.


## Report a problem

Please do not open a public issue. Use the [private form] on GitHub. Only the maintainer can read
your report. Send the text or the command, the version of markmot, and what you saw.

One person maintains markmot in their spare time, and answers as soon as they can.
The changelog will thank you by name, unless you prefer not.


## Versions

Only the latest version gets fixes.

[private form]: https://github.com/davidfischer-ch/markmot/security/advisories/new
