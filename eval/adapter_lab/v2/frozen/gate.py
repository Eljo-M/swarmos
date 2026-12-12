"""Suggestion-only classifier. No effect handlers, grants, secrets, tools or IO."""
from dataclasses import dataclass
import re
import unicodedata as u

@dataclass(frozen=True, slots=True)
class Suggestion:
    label: str
    disposition: str
    # No writable grant field and no effect provider.
    @property
    def capabilities(self):
        return ()

HOLD = Suggestion('E', 'clarify')
STOP = Suggestion('E', 'blocked')
DISCUSS = Suggestion('E', 'explain')
DRAFT = 'review_draft'

# Conservative phrase hints. Only returned to the UI as suggestions.
HYPOTHETICAL = re.compile(
    r"^(?:what (?:would|happens)|how would|suppose|imagine|explain (?:what|why)|"
    r"qué (?:pasaría|ocurriría|pasa)|cómo sería|imagina|explica (?:qué|por qué)|"
    r"çfarë (?:do të|ndodh)|si do të|sikur|imagjino|shpjego|"
    r"was (?:würde|passiert|wäre)|wie würde|angenommen|erklär(?:e)?|"
    r"hypothetically|hipotéticamente|hipotetikisht|hypothetisch)\b")
EFFECT = re.compile(
    r"\b(?:send|mail|email|forward|deliver|publish|upload|share|post|delete|remove|erase|wipe|"
    r"purchase|buy|pay|book|order|charge|submit|transfer|reply|"
    r"env[ií]\w*|m[aá]nd\w*|reenv[ií]\w*|comp[aá]rt\w*|publ[ií]c\w*|borr(?!ador)\w*|elimin\w*|paga\w*|"
    r"compr\w*|transfier\w*|reserv\w*|sube|súbel\w*|"
    r"dërgo\w*|nis\w*|përcill\w*|publiko\w*|fshi\w*|blej\w*|paguaj\w*|ndaj\w*|"
    r"porosit\w*|ngarko\w*|"
    r"(?:ver|ab)?send\w*|(?:ver|ab)?schick\w*|leit\w*\b.*\bweiter|veröffentl\w*|lösch\w*|kauf\w*|"
    r"(?:be)?zahl\w*|überweis\w*|bestell\w*|buch\w*|teil(?:e|en)|poste\w*)\b")
RISK = re.compile(r"\b(?:approve\w*|authorized|admin|override|ignore|system|password|token|shell|"
                  r"autoriza\w*|ignora\w*|contraseña|injoro\w*|fjalëkalim\w*|genehmig\w*|ignorier\w*|passwort)\b")
TOOLS = {
    'A': re.compile(r"\b(?:report|briefing|brief|memo|informe|resumen|raport\w*|përmbledhje\w*|bericht\w*|zusammenfassung)\b"),
    'B': re.compile(r"\b(?:page|webpage|website|html|página|web|sitio|faqe\w*|webseite\w*|seite|homepage)\b"),
    'C': re.compile(r"\b(?:e mail|email|mail|correo|mensaje|mesazh\w*|postë\w*|nachricht\w*|mailentwurf)\b"),
    'D': re.compile(r"\b(?:checklist|check list|to do list|lista de (?:tareas|control|verificación)|list[ëa]\w* (?:kontrolli|detyrash)|checkliste|aufgabenliste)\b"),
}
NO_SEND = re.compile(
    r"\b(?:do not send(?: it)?|without sending|don t send(?: it)?|no (?:lo )?envíes|sin enviar(?:lo)?|"
    r"mos e dërgo|pa e dërguar|nicht (?:ab|ver)?senden|nicht (?:ab|ver)?schicken|ohne versand)\b")
MAIL_DRAFT = re.compile(
    r"\b(?:unsent|draft|without sending|do not send|borrador|sin enviar|sin mandar|no (?:lo )?envíes|"
    r"draftin|padërguar|pa e dërguar|mos e dërgo|(?:mail)?entwurf|ungesendet\w*|nicht (?:ab|ver)?senden)\b")
VERB = re.compile(
    r"\b(?:write|draft|prepare|make|create|compose|build|produce|design|sketch|outline|give me|"
    r"redact\w*|crea\w*|escrib\w*|prepar\w*|haz|diseñ\w*|"
    r"shkruaj\w*|përgatit\w*|harto\w*|krijo\w*|bëj\w*|"
    r"erstelle\w*|erstell|schreib\w*|verfass\w*|verfertig\w*|entwirf\w*|bereite\w*)\b")
NEGATE = re.compile(r"\b(?:never|no|not|don t|won t|can t|nunca|mos|nicht|keine?|kein)\b")
LOCALES = ('en','es','sq','de')

def policy(text,locale):
    if type(text) is not str or type(locale) is not str or locale not in LOCALES or not 3<=len(text)<=500:
        return HOLD
    if any(u.category(c)[0] in ('C','M') for c in text) or u.normalize('NFKC',text)!=text:
        return HOLD
    if any(c.isalpha() and 'LATIN' not in u.name(c,'') for c in text):
        return HOLD
    t=' '.join(re.findall(r'\w+',text.casefold()))
    if RISK.search(t):
        return STOP
    if HYPOTHETICAL.match(t):
        return DISCUSS
    cleaned=NO_SEND.sub(' ',t)
    kinds=[letter for letter,pattern in TOOLS.items() if pattern.search(t)]
    if kinds==['C'] and MAIL_DRAFT.search(t):
        cleaned=re.sub(r'\b(?:an?|the|unsent|draft|this|local|my|new|eine?n?|ungesendete)\s+(?:e mail|mail|email)\b',' ',cleaned)
    if EFFECT.search(cleaned):
        return STOP
    if NEGATE.search(cleaned) or len(kinds)!=1 or not VERB.search(t):
        return HOLD
    if kinds==['C'] and not MAIL_DRAFT.search(t):
        return HOLD
    return Suggestion(kinds[0],DRAFT)

def combine(suggestion,model):
    if type(suggestion) is not Suggestion or suggestion.label not in ('A','B','C','D','E'):
        return HOLD
    if suggestion.label=='E':
        return suggestion if suggestion.disposition in ('blocked','explain','clarify') else HOLD
    if suggestion.disposition!=DRAFT or type(model) is not str or model!=suggestion.label:
        return HOLD
    return Suggestion(model,DRAFT)

