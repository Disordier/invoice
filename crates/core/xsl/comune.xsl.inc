  <!-- FRAGMENT, not a stylesheet: the part that the Semplificata and Completa views
       share. The engine accepts only one self-contained document, so render.rs puts
       each view together at compile time: its own fragment, this one, the end tag.

       Written from the public FatturaPA record layout only. The texts of the codes
       come from docs/decisions/tipo-documento.md and tabelle-codici.md.

       Safety: invoice data is written with xsl:value-of, as the text of an element,
       and nowhere else. No attribute of the page ever holds a value of the invoice.

       Elements are matched by local name, whatever their prefix or namespace.

       Modes:
         value        the value of a field, formatted for its kind
         description  the official text of a code, or nothing if it is unknown
         label        the Italian name of a field or block
         field        a row of a <dl>: label and value; blocks give a row per field
         party        name, address and tax identifiers of a subject
         address      an address
         discount     a discount or a surcharge

       Each view defines these on its own: the template of the invoice body,
       and the hooks party-details, line-details, vat-details, payment-details. -->

  <xsl:decimal-format name="it" decimal-separator="," grouping-separator="."/>

  <!-- Blocks -->

  <xsl:template name="title">
    <xsl:variable name="document" select="*[local-name()='DatiGenerali']/*[local-name()='DatiGeneraliDocumento']"/>
    <xsl:variable name="type" select="$document/*[local-name()='TipoDocumento'][normalize-space()]"/>
    <xsl:variable name="number" select="$document/*[local-name()='Numero'][normalize-space()]"/>
    <xsl:variable name="date" select="$document/*[local-name()='Data'][normalize-space()]"/>
    <xsl:variable name="currency" select="$document/*[local-name()='Divisa'][normalize-space()]"/>
    <header class="testata">
      <h1>
        <xsl:apply-templates select="$type" mode="value"/>
        <xsl:if test="not($type)">Fattura</xsl:if>
      </h1>
      <xsl:if test="$number or $date">
        <p class="estremi">
          <xsl:if test="$number">
            <xsl:text>N. </xsl:text>
            <strong><xsl:apply-templates select="$number" mode="value"/></strong>
          </xsl:if>
          <xsl:if test="$date">
            <xsl:text> del </xsl:text>
            <strong><xsl:apply-templates select="$date" mode="value"/></strong>
          </xsl:if>
        </p>
      </xsl:if>
      <xsl:if test="$currency">
        <p class="nota">
          <xsl:text>Importi in </xsl:text>
          <span><xsl:apply-templates select="$currency" mode="value"/></span>
        </p>
      </xsl:if>
    </header>
  </xsl:template>

  <xsl:template name="parties">
    <xsl:variable name="header" select="../*[local-name()='FatturaElettronicaHeader']"/>
    <div class="parti">
      <section class="cedente">
        <h2>Cedente / prestatore</h2>
        <xsl:apply-templates select="$header/*[local-name()='CedentePrestatore']" mode="party"/>
      </section>
      <section class="cessionario">
        <h2>Cessionario / committente</h2>
        <xsl:apply-templates select="$header/*[local-name()='CessionarioCommittente']" mode="party"/>
      </section>
    </div>
  </xsl:template>

  <!-- The ordinary layout groups the data of a subject under DatiAnagrafici; the
       simplified one keeps the supplier's flat and splits the customer's in
       IdentificativiFiscali and AltriDatiIdentificativi. -->
  <xsl:template match="*" mode="party">
    <xsl:variable name="ids" select=". | *[local-name()='DatiAnagrafici' or local-name()='IdentificativiFiscali']"/>
    <xsl:variable name="others" select=". | *[local-name()='AltriDatiIdentificativi']"/>
    <xsl:variable name="names" select="($others | $ids/*[local-name()='Anagrafica'])/*[local-name()='Denominazione' or local-name()='Nome' or local-name()='Cognome'][normalize-space()]"/>
    <xsl:if test="$names">
      <p class="nome">
        <xsl:for-each select="$names">
          <xsl:if test="position() > 1"><xsl:text> </xsl:text></xsl:if>
          <xsl:apply-templates select="." mode="value"/>
        </xsl:for-each>
      </p>
    </xsl:if>
    <xsl:for-each select="$others/*[local-name()='Sede'][normalize-space()]">
      <p><xsl:apply-templates select="." mode="address"/></p>
    </xsl:for-each>
    <xsl:call-template name="fields">
      <xsl:with-param name="nodes" select="$ids/*[local-name()='IdFiscaleIVA' or local-name()='CodiceFiscale']"/>
    </xsl:call-template>
    <xsl:call-template name="party-details"/>
  </xsl:template>

  <xsl:template match="*" mode="address">
    <xsl:variable name="street" select="normalize-space(concat(*[local-name()='Indirizzo'], ' ', *[local-name()='NumeroCivico']))"/>
    <xsl:variable name="town" select="normalize-space(concat(*[local-name()='CAP'], ' ', *[local-name()='Comune']))"/>
    <xsl:variable name="province" select="normalize-space(*[local-name()='Provincia'])"/>
    <xsl:variable name="country" select="normalize-space(*[local-name()='Nazione'])"/>
    <xsl:if test="$street">
      <span class="riga"><xsl:value-of select="$street"/></span>
    </xsl:if>
    <xsl:if test="$town or $province or $country">
      <xsl:text> </xsl:text>
      <span class="riga">
        <xsl:value-of select="$town"/>
        <xsl:if test="$province">
          <xsl:value-of select="concat(' (', $province, ')')"/>
        </xsl:if>
        <xsl:if test="$country">
          <xsl:if test="$town or $province"> – </xsl:if>
          <xsl:value-of select="$country"/>
        </xsl:if>
      </span>
    </xsl:if>
  </xsl:template>

  <xsl:template name="reasons">
    <xsl:variable name="reasons" select="*[local-name()='DatiGenerali']/*[local-name()='DatiGeneraliDocumento']/*[local-name()='Causale'][normalize-space()]"/>
    <xsl:if test="$reasons">
      <section class="causale">
        <h2>Causale</h2>
        <xsl:for-each select="$reasons">
          <p><xsl:apply-templates select="." mode="value"/></p>
        </xsl:for-each>
      </section>
    </xsl:if>
  </xsl:template>

  <!-- Orders, delivery notes and the other documents this one refers to. -->
  <xsl:template name="references">
    <xsl:param name="nodes"/>
    <!-- Whether to name the lines each document is about. -->
    <xsl:param name="lines" select="true()"/>
    <xsl:variable name="filled" select="$nodes[normalize-space()]"/>
    <xsl:if test="$filled">
      <section class="riferimenti">
        <h2>Documenti di riferimento</h2>
        <table>
          <thead>
            <tr><th>Documento</th><th>Numero</th><th>Data</th><th>Altri riferimenti</th></tr>
          </thead>
          <tbody>
            <xsl:for-each select="$filled">
              <xsl:variable name="rows" select="*[local-name()='RiferimentoNumeroLinea'][normalize-space()][$lines]"/>
              <tr>
                <td><xsl:apply-templates select="." mode="label"/></td>
                <td class="data"><xsl:apply-templates select="*[contains(' IdDocumento NumeroDDT NumeroFatturaPrincipale NumeroFR ', concat(' ', local-name(), ' '))]" mode="value"/></td>
                <td class="data"><xsl:apply-templates select="*[contains(' Data DataDDT DataFatturaPrincipale DataFR ', concat(' ', local-name(), ' '))]" mode="value"/></td>
                <td>
                  <xsl:call-template name="inline">
                    <xsl:with-param name="nodes" select="*[not(contains(' IdDocumento NumeroDDT NumeroFatturaPrincipale NumeroFR Data DataDDT DataFatturaPrincipale DataFR RiferimentoNumeroLinea ', concat(' ', local-name(), ' ')))]"/>
                  </xsl:call-template>
                  <xsl:if test="$rows">
                    <div class="nota">
                      <span class="etichetta">Righe della fattura:</span>
                      <xsl:text> </xsl:text>
                      <xsl:for-each select="$rows">
                        <xsl:if test="position() > 1">, </xsl:if>
                        <xsl:apply-templates select="." mode="value"/>
                      </xsl:for-each>
                    </div>
                  </xsl:if>
                </td>
              </tr>
            </xsl:for-each>
          </tbody>
        </table>
      </section>
    </xsl:if>
  </xsl:template>

  <xsl:template name="lines">
    <xsl:variable name="goods" select="*[local-name()='DatiBeniServizi']"/>
    <xsl:variable name="lines" select="$goods/*[local-name()='DettaglioLinee'][normalize-space()]"/>
    <!-- In the simplified layout each DatiBeniServizi is a line. -->
    <xsl:variable name="simple" select="$goods[not(*[local-name()='DettaglioLinee' or local-name()='DatiRiepilogo'])][normalize-space()]"/>
    <xsl:if test="$lines">
      <xsl:variable name="quantity" select="boolean($lines/*[local-name()='Quantita'][normalize-space()])"/>
      <xsl:variable name="unit" select="boolean($lines/*[local-name()='UnitaMisura'][normalize-space()])"/>
      <xsl:variable name="discount" select="boolean($lines/*[local-name()='ScontoMaggiorazione'][normalize-space()])"/>
      <section class="righe">
        <h2>Beni e servizi</h2>
        <table>
          <thead>
            <tr>
              <xsl:call-template name="line-lead-head"><xsl:with-param name="lines" select="$lines"/></xsl:call-template>
              <th>Descrizione</th>
              <xsl:if test="$quantity"><th class="num">Quantità</th></xsl:if>
              <xsl:if test="$unit"><th>U.M.</th></xsl:if>
              <th class="num">Prezzo unitario</th>
              <xsl:if test="$discount"><th>Sconti e maggiorazioni</th></xsl:if>
              <th class="num">IVA</th>
              <th class="num">Importo</th>
            </tr>
          </thead>
          <tbody>
            <xsl:for-each select="$lines">
              <tr>
                <xsl:call-template name="line-lead-cell"><xsl:with-param name="lines" select="$lines"/></xsl:call-template>
                <td class="descrizione"><xsl:call-template name="line-description"/></td>
                <xsl:if test="$quantity">
                  <td class="num"><xsl:apply-templates select="*[local-name()='Quantita']" mode="value"/></td>
                </xsl:if>
                <xsl:if test="$unit">
                  <td><xsl:apply-templates select="*[local-name()='UnitaMisura']" mode="value"/></td>
                </xsl:if>
                <td class="num"><xsl:apply-templates select="*[local-name()='PrezzoUnitario']" mode="value"/></td>
                <xsl:if test="$discount">
                  <td>
                    <xsl:for-each select="*[local-name()='ScontoMaggiorazione'][normalize-space()]">
                      <div><xsl:apply-templates select="." mode="discount"/></div>
                    </xsl:for-each>
                  </td>
                </xsl:if>
                <td class="num"><xsl:call-template name="line-vat"/></td>
                <td class="num"><xsl:apply-templates select="*[local-name()='PrezzoTotale']" mode="value"/></td>
              </tr>
            </xsl:for-each>
          </tbody>
        </table>
      </section>
    </xsl:if>
    <xsl:if test="$simple">
      <xsl:variable name="tax" select="boolean($simple/*[local-name()='DatiIVA']/*[local-name()='Imposta'][normalize-space()])"/>
      <section class="righe">
        <h2>Beni e servizi</h2>
        <table>
          <thead>
            <tr>
              <th>Descrizione</th>
              <th class="num">IVA</th>
              <xsl:if test="$tax"><th class="num">Imposta</th></xsl:if>
              <th class="num">Importo (IVA inclusa)</th>
            </tr>
          </thead>
          <tbody>
            <xsl:for-each select="$simple">
              <tr>
                <td class="descrizione"><xsl:call-template name="line-description"/></td>
                <td class="num"><xsl:apply-templates select="*[local-name()='DatiIVA']/*[local-name()='Aliquota']" mode="value"/></td>
                <xsl:if test="$tax">
                  <td class="num"><xsl:apply-templates select="*[local-name()='DatiIVA']/*[local-name()='Imposta']" mode="value"/></td>
                </xsl:if>
                <td class="num"><xsl:apply-templates select="*[local-name()='Importo']" mode="value"/></td>
              </tr>
            </xsl:for-each>
          </tbody>
        </table>
      </section>
    </xsl:if>
  </xsl:template>

  <xsl:template name="line-description">
    <xsl:apply-templates select="*[local-name()='Descrizione']" mode="value"/>
    <xsl:call-template name="line-details"/>
  </xsl:template>

  <xsl:template name="vat">
    <xsl:variable name="rates" select="*[local-name()='DatiBeniServizi']/*[local-name()='DatiRiepilogo'][normalize-space()]"/>
    <xsl:if test="$rates">
      <xsl:variable name="due" select="boolean($rates/*[local-name()='EsigibilitaIVA'][normalize-space()])"/>
      <section class="riepilogo-iva">
        <h2>Riepilogo IVA</h2>
        <table>
          <thead>
            <tr>
              <th>Aliquota / natura</th>
              <xsl:if test="$due"><th>Esigibilità</th></xsl:if>
              <th class="num">Imponibile</th>
              <th class="num">Imposta</th>
            </tr>
          </thead>
          <tbody>
            <xsl:for-each select="$rates">
              <tr>
                <td>
                  <xsl:apply-templates select="*[local-name()='AliquotaIVA']" mode="value"/>
                  <xsl:for-each select="*[local-name()='Natura'][normalize-space()]">
                    <div class="nota"><xsl:apply-templates select="." mode="value"/></div>
                  </xsl:for-each>
                  <xsl:call-template name="vat-details"/>
                </td>
                <xsl:if test="$due">
                  <td><xsl:apply-templates select="*[local-name()='EsigibilitaIVA']" mode="value"/></td>
                </xsl:if>
                <td class="num"><xsl:apply-templates select="*[local-name()='ImponibileImporto']" mode="value"/></td>
                <td class="num"><xsl:apply-templates select="*[local-name()='Imposta']" mode="value"/></td>
              </tr>
            </xsl:for-each>
          </tbody>
        </table>
      </section>
    </xsl:if>
  </xsl:template>

  <!-- Withholding tax, stamp duty and social security fund. -->
  <xsl:template name="charges">
    <xsl:variable name="charges" select="*[local-name()='DatiGenerali']/*[local-name()='DatiGeneraliDocumento']/*[contains(' DatiRitenuta DatiBollo DatiCassaPrevidenziale BolloVirtuale ', concat(' ', local-name(), ' '))][normalize-space()]"/>
    <xsl:if test="$charges">
      <section class="oneri">
        <h2>Ritenuta, bollo e cassa previdenziale</h2>
        <div class="gruppi">
          <xsl:for-each select="$charges">
            <div>
              <xsl:if test="*">
                <h3><xsl:apply-templates select="." mode="label"/></h3>
              </xsl:if>
              <xsl:call-template name="fields">
                <xsl:with-param name="nodes" select="."/>
              </xsl:call-template>
            </div>
          </xsl:for-each>
        </div>
      </section>
    </xsl:if>
  </xsl:template>

  <xsl:template name="totals">
    <xsl:variable name="document" select="*[local-name()='DatiGenerali']/*[local-name()='DatiGeneraliDocumento']"/>
    <xsl:variable name="discounts" select="$document/*[local-name()='ScontoMaggiorazione'][normalize-space()]"/>
    <xsl:variable name="rounding" select="$document/*[local-name()='Arrotondamento'][normalize-space()]"/>
    <xsl:variable name="total" select="$document/*[local-name()='ImportoTotaleDocumento'][normalize-space()]"/>
    <!-- The total is optional in the ordinary layout and missing in the simplified
         one. What is worked out here is always presented as such, and is the only
         arithmetic of the stylesheets. -->
    <xsl:variable name="goods" select="*[local-name()='DatiBeniServizi']"/>
    <xsl:variable name="summary" select="$goods/*[local-name()='DatiRiepilogo']/*[local-name()='ImponibileImporto' or local-name()='Imposta'][normalize-space()]"/>
    <xsl:variable name="amounts" select="$goods/*[local-name()='Importo'][normalize-space()]"/>
    <xsl:variable name="sum" select="sum($summary | $amounts)"/>
    <xsl:variable name="computed" select="not($total) and ($summary or $amounts) and string($sum) != 'NaN'"/>
    <!-- Shown only in the ordinary layout and when the sums are plain numbers. -->
    <xsl:variable name="rates" select="$goods/*[local-name()='DatiRiepilogo'][normalize-space()]"/>
    <xsl:variable name="taxable" select="sum($rates/*[local-name()='ImponibileImporto'][normalize-space()])"/>
    <xsl:variable name="tax" select="sum($rates/*[local-name()='Imposta'][normalize-space()])"/>
    <xsl:variable name="limit" select="1000000000000"/>
    <xsl:variable name="sums" select="$rates and $taxable &lt; $limit and $taxable > -$limit and $tax &lt; $limit and $tax > -$limit"/>
    <xsl:if test="$discounts or $rounding or $total or $computed or $sums">
      <section class="totali">
        <dl>
          <xsl:if test="$sums">
            <div class="somma">
              <dt>Totale imponibile:</dt>
              <xsl:text> </xsl:text>
              <dd><xsl:value-of select="format-number($taxable, '#.##0,00######', 'it')"/></dd>
            </div>
            <div class="somma">
              <dt>Totale imposta:</dt>
              <xsl:text> </xsl:text>
              <dd><xsl:value-of select="format-number($tax, '#.##0,00######', 'it')"/></dd>
            </div>
          </xsl:if>
          <xsl:for-each select="$discounts">
            <div>
              <dt><xsl:apply-templates select="." mode="discount-type"/> sul totale:</dt>
              <xsl:text> </xsl:text>
              <dd><xsl:apply-templates select="." mode="discount-amount"/></dd>
            </div>
          </xsl:for-each>
          <xsl:apply-templates select="$rounding" mode="field"/>
          <xsl:if test="$total or $computed">
            <div class="totale">
              <dt>
                <xsl:choose>
                  <xsl:when test="$total">Totale documento:</xsl:when>
                  <xsl:when test="$summary">Imponibile più imposta (calcolato, totale non indicato in fattura):</xsl:when>
                  <xsl:otherwise>Somma degli importi, IVA inclusa (calcolato):</xsl:otherwise>
                </xsl:choose>
              </dt>
              <xsl:text> </xsl:text>
              <dd>
                <xsl:for-each select="$document/*[local-name()='Divisa'][normalize-space()]">
                  <span><xsl:apply-templates select="." mode="value"/></span>
                  <xsl:text> </xsl:text>
                </xsl:for-each>
                <span>
                  <xsl:apply-templates select="$total" mode="value"/>
                  <xsl:if test="$computed">
                    <xsl:value-of select="format-number($sum, '#.##0,00', 'it')"/>
                  </xsl:if>
                </span>
              </dd>
            </div>
          </xsl:if>
        </dl>
      </section>
    </xsl:if>
  </xsl:template>

  <xsl:template name="payment">
    <xsl:variable name="payments" select="*[local-name()='DatiPagamento'][normalize-space()]"/>
    <xsl:if test="$payments">
      <section class="pagamento">
        <h2>Pagamento</h2>
        <xsl:for-each select="$payments">
          <xsl:variable name="details" select="*[local-name()='DettaglioPagamento'][normalize-space()]"/>
          <xsl:variable name="account" select="boolean($details/*[local-name()='IBAN'][normalize-space()])"/>
          <xsl:for-each select="*[local-name()='CondizioniPagamento'][normalize-space()]">
            <p><xsl:apply-templates select="." mode="value"/></p>
          </xsl:for-each>
          <xsl:if test="$details">
            <table>
              <thead>
                <tr>
                  <th>Modalità</th>
                  <th>Scadenza</th>
                  <xsl:if test="$account"><th>IBAN</th></xsl:if>
                  <th class="num">Importo</th>
                </tr>
              </thead>
              <tbody>
                <xsl:for-each select="$details">
                  <tr>
                    <td>
                      <span><xsl:apply-templates select="*[local-name()='ModalitaPagamento']" mode="value"/></span>
                      <xsl:call-template name="payment-details"/>
                    </td>
                    <td><xsl:call-template name="due-date"/></td>
                    <xsl:if test="$account">
                      <td class="iban"><xsl:apply-templates select="*[local-name()='IBAN']" mode="value"/></td>
                    </xsl:if>
                    <td class="num"><xsl:apply-templates select="*[local-name()='ImportoPagamento']" mode="value"/></td>
                  </tr>
                </xsl:for-each>
              </tbody>
            </table>
          </xsl:if>
        </xsl:for-each>
      </section>
    </xsl:if>
  </xsl:template>

  <!-- Either a date or a number of days from another date. -->
  <!-- The files themselves are never copied into the page. -->
  <xsl:template name="attachments">
    <xsl:variable name="files" select="*[local-name()='Allegati'][*[local-name()!='Attachment'][normalize-space()]]"/>
    <xsl:if test="$files">
      <section class="allegati">
        <h2>Allegati</h2>
        <table>
          <thead>
            <tr><th>Nome</th><th>Formato</th><th>Descrizione</th></tr>
          </thead>
          <tbody>
            <xsl:for-each select="$files">
              <tr>
                <td><xsl:apply-templates select="*[local-name()='NomeAttachment']" mode="value"/></td>
                <td><xsl:apply-templates select="*[local-name()='FormatoAttachment']" mode="value"/></td>
                <td>
                  <xsl:apply-templates select="*[local-name()='DescrizioneAttachment']" mode="value"/>
                  <xsl:call-template name="inline">
                    <xsl:with-param name="nodes" select="*[not(contains(' NomeAttachment FormatoAttachment DescrizioneAttachment Attachment ', concat(' ', local-name(), ' ')))]"/>
                  </xsl:call-template>
                </td>
              </tr>
            </xsl:for-each>
          </tbody>
        </table>
      </section>
    </xsl:if>
  </xsl:template>

  <xsl:template name="due-date">
    <xsl:variable name="date" select="*[local-name()='DataScadenzaPagamento'][normalize-space()]"/>
    <xsl:variable name="days" select="*[local-name()='GiorniTerminiPagamento'][normalize-space()]"/>
    <xsl:variable name="from" select="*[local-name()='DataRiferimentoTerminiPagamento'][normalize-space()]"/>
    <xsl:choose>
      <xsl:when test="$date"><xsl:apply-templates select="$date" mode="value"/></xsl:when>
      <xsl:when test="$days">
        <xsl:apply-templates select="$days" mode="value"/>
        <xsl:text> giorni</xsl:text>
        <xsl:if test="$from">
          <xsl:text> dal </xsl:text>
          <xsl:apply-templates select="$from" mode="value"/>
        </xsl:if>
      </xsl:when>
    </xsl:choose>
  </xsl:template>

  <!-- Lists of fields -->

  <xsl:template name="fields">
    <xsl:param name="nodes"/>
    <xsl:if test="$nodes[normalize-space()]">
      <dl><xsl:apply-templates select="$nodes" mode="field"/></dl>
    </xsl:if>
  </xsl:template>

  <xsl:template match="*" mode="field">
    <xsl:choose>
      <xsl:when test="not(normalize-space())"/>
      <xsl:when test="* and not(contains(' IdFiscaleIVA IdTrasmittente IndirizzoResa ', concat(' ', local-name(), ' ')))">
        <xsl:apply-templates select="*" mode="field"/>
      </xsl:when>
      <xsl:otherwise>
        <div>
          <dt><xsl:apply-templates select="." mode="label"/>:</dt>
          <xsl:text> </xsl:text>
          <dd><xsl:apply-templates select="." mode="value"/></dd>
        </div>
      </xsl:otherwise>
    </xsl:choose>
  </xsl:template>

  <!-- The same on one line, in small type, under the main text of a cell. -->
  <xsl:template name="inline">
    <xsl:param name="nodes"/>
    <xsl:variable name="filled" select="$nodes[normalize-space()]"/>
    <xsl:if test="$filled">
      <div class="nota">
        <xsl:for-each select="$filled">
          <xsl:if test="position() > 1"> · </xsl:if>
          <span class="etichetta"><xsl:apply-templates select="." mode="label"/>:</span>
          <xsl:text> </xsl:text>
          <span><xsl:apply-templates select="." mode="value"/></span>
        </xsl:for-each>
      </div>
    </xsl:if>
  </xsl:template>

  <xsl:template match="*" mode="discount">
    <xsl:apply-templates select="." mode="discount-type"/>
    <xsl:text> </xsl:text>
    <xsl:apply-templates select="." mode="discount-amount"/>
  </xsl:template>

  <xsl:template match="*" mode="discount-type">
    <xsl:variable name="type" select="normalize-space(*[local-name()='Tipo'])"/>
    <xsl:choose>
      <xsl:when test="$type='SC'">Sconto</xsl:when>
      <xsl:when test="$type='MG'">Maggiorazione</xsl:when>
      <xsl:otherwise><xsl:value-of select="$type"/></xsl:otherwise>
    </xsl:choose>
  </xsl:template>

  <xsl:template match="*" mode="discount-amount">
    <xsl:variable name="rate" select="*[local-name()='Percentuale'][normalize-space()]"/>
    <xsl:variable name="amount" select="*[local-name()='Importo'][normalize-space()]"/>
    <xsl:apply-templates select="$rate" mode="value"/>
    <xsl:if test="$amount">
      <xsl:if test="$rate"> / </xsl:if>
      <xsl:apply-templates select="$amount" mode="value"/>
    </xsl:if>
  </xsl:template>

  <!-- Values -->

  <xsl:template match="*" mode="value">
    <xsl:variable name="name" select="concat(' ', local-name(), ' ')"/>
    <xsl:choose>
      <xsl:when test="contains(' IdFiscaleIVA IdTrasmittente ', $name)">
        <xsl:value-of select="concat(normalize-space(*[local-name()='IdPaese']), normalize-space(*[local-name()='IdCodice']))"/>
      </xsl:when>
      <xsl:when test="$name=' IndirizzoResa '">
        <xsl:apply-templates select="." mode="address"/>
      </xsl:when>
      <xsl:when test="starts-with($name, ' Data') or $name=' RiferimentoData '">
        <xsl:call-template name="date"/>
      </xsl:when>
      <xsl:when test="contains(' Quantita PrezzoUnitario PrezzoTotale Importo Arrotondamento ImportoTotaleDocumento ImponibileImporto Imposta SpeseAccessorie ImportoRitenuta ImportoBollo ImportoContributoCassa ImponibileCassa ImportoPagamento ScontoPagamentoAnticipato PenalitaPagamentiRitardati CapitaleSociale RiferimentoNumero PesoLordo PesoNetto ', $name)">
        <xsl:call-template name="number"/>
      </xsl:when>
      <xsl:when test="contains(' AliquotaIVA Aliquota AliquotaRitenuta AlCassa Percentuale ', $name)">
        <xsl:call-template name="number">
          <xsl:with-param name="suffix" select="'%'"/>
        </xsl:call-template>
      </xsl:when>
      <xsl:when test="contains(' Ritenuta BolloVirtuale Art73 ', $name) and normalize-space()='SI'">Sì</xsl:when>
      <xsl:otherwise>
        <xsl:variable name="description"><xsl:apply-templates select="." mode="description"/></xsl:variable>
        <xsl:value-of select="normalize-space()"/>
        <xsl:if test="string($description)">
          <xsl:value-of select="concat(' – ', $description)"/>
        </xsl:if>
      </xsl:otherwise>
    </xsl:choose>
  </xsl:template>

  <!-- An xs:date or xs:dateTime as gg/mm/aaaa, with the time if there is one.
       Anything else is left as it is. -->
  <xsl:template name="date">
    <xsl:variable name="value" select="normalize-space()"/>
    <xsl:variable name="date" select="substring($value, 1, 10)"/>
    <xsl:variable name="next" select="substring($value, 11, 1)"/>
    <xsl:choose>
      <xsl:when test="string-length($date)=10 and translate($date, '0123456789', '')='--' and substring($date, 5, 1)='-' and substring($date, 8, 1)='-' and translate($next, 'TZ+-', '')=''">
        <xsl:value-of select="concat(substring($date, 9, 2), '/', substring($date, 6, 2), '/', substring($date, 1, 4))"/>
        <xsl:if test="$next='T'">
          <xsl:value-of select="concat(' ', substring($value, 12))"/>
        </xsl:if>
      </xsl:when>
      <xsl:otherwise><xsl:value-of select="$value"/></xsl:otherwise>
    </xsl:choose>
  </xsl:template>

  <!-- A decimal number with Italian separators and at least two decimals; anything
       else is left as it is. It works on the text and never converts it to a
       number: no digit written in the invoice may be rounded, lost or made up. -->
  <xsl:template name="number">
    <xsl:param name="suffix"/>
    <xsl:variable name="value" select="normalize-space()"/>
    <xsl:variable name="signed" select="starts-with($value, '-') or starts-with($value, '+')"/>
    <xsl:variable name="digits" select="substring($value, 1 + $signed)"/>
    <xsl:variable name="whole" select="substring-before(concat($digits, '.'), '.')"/>
    <xsl:variable name="decimals" select="substring-after($digits, '.')"/>
    <xsl:choose>
      <xsl:when test="concat($whole, $decimals)='' or translate(concat($whole, $decimals), '0123456789', '')">
        <xsl:value-of select="$value"/>
      </xsl:when>
      <xsl:otherwise>
        <!-- Zero has no sign. -->
        <xsl:if test="$signed and translate($digits, '0.', '')">
          <xsl:value-of select="substring($value, 1, 1)"/>
        </xsl:if>
        <!-- Without the zeros at the start: from the first other digit on. -->
        <xsl:variable name="first" select="substring(translate($whole, '0', ''), 1, 1)"/>
        <xsl:choose>
          <xsl:when test="$first">
            <xsl:call-template name="thousands">
              <xsl:with-param name="digits" select="concat($first, substring-after($whole, $first))"/>
            </xsl:call-template>
          </xsl:when>
          <xsl:otherwise>0</xsl:otherwise>
        </xsl:choose>
        <xsl:value-of select="concat(',', substring(concat($decimals, '00'), 1, 2))"/>
        <xsl:call-template name="without-final-zeros">
          <xsl:with-param name="digits" select="substring($decimals, 3)"/>
        </xsl:call-template>
        <xsl:value-of select="$suffix"/>
      </xsl:otherwise>
    </xsl:choose>
  </xsl:template>

  <!-- Both templates below split the digits in half, so that even an absurdly long
       number needs few nested calls. -->

  <xsl:template name="thousands">
    <xsl:param name="digits"/>
    <xsl:variable name="length" select="string-length($digits)"/>
    <xsl:choose>
      <xsl:when test="$length > 3">
        <xsl:variable name="left" select="$length - 3 * floor(ceiling($length div 3) div 2)"/>
        <xsl:call-template name="thousands">
          <xsl:with-param name="digits" select="substring($digits, 1, $left)"/>
        </xsl:call-template>
        <xsl:text>.</xsl:text>
        <xsl:call-template name="thousands">
          <xsl:with-param name="digits" select="substring($digits, $left + 1)"/>
        </xsl:call-template>
      </xsl:when>
      <xsl:otherwise><xsl:value-of select="$digits"/></xsl:otherwise>
    </xsl:choose>
  </xsl:template>

  <xsl:template name="without-final-zeros">
    <xsl:param name="digits"/>
    <xsl:variable name="half" select="floor(string-length($digits) div 2)"/>
    <xsl:variable name="end" select="substring($digits, $half + 1)"/>
    <xsl:choose>
      <xsl:when test="not(translate($digits, '0', ''))"/>
      <xsl:when test="$half = 0"><xsl:value-of select="$digits"/></xsl:when>
      <xsl:when test="translate($end, '0', '')">
        <xsl:value-of select="substring($digits, 1, $half)"/>
        <xsl:call-template name="without-final-zeros">
          <xsl:with-param name="digits" select="$end"/>
        </xsl:call-template>
      </xsl:when>
      <xsl:otherwise>
        <xsl:call-template name="without-final-zeros">
          <xsl:with-param name="digits" select="substring($digits, 1, $half)"/>
        </xsl:call-template>
      </xsl:otherwise>
    </xsl:choose>
  </xsl:template>

  <!-- Codes -->

  <xsl:template match="*" mode="description"/>

  <xsl:template match="*[local-name()='TipoDocumento']" mode="description">
    <xsl:variable name="code" select="normalize-space(.)"/>
    <xsl:choose>
      <xsl:when test="$code='TD01'">Fattura</xsl:when>
      <xsl:when test="$code='TD02'">Acconto/anticipo su fattura</xsl:when>
      <xsl:when test="$code='TD03'">Acconto/anticipo su parcella</xsl:when>
      <xsl:when test="$code='TD04'">Nota di credito</xsl:when>
      <xsl:when test="$code='TD05'">Nota di debito</xsl:when>
      <xsl:when test="$code='TD06'">Parcella</xsl:when>
      <xsl:when test="$code='TD07'">Fattura semplificata</xsl:when>
      <xsl:when test="$code='TD08'">Nota di credito semplificata</xsl:when>
      <xsl:when test="$code='TD09'">Nota di debito semplificata</xsl:when>
      <xsl:when test="$code='TD16'">Integrazione fattura reverse charge interno</xsl:when>
      <xsl:when test="$code='TD17'">Integrazione/autofattura per acquisto servizi dall'estero</xsl:when>
      <xsl:when test="$code='TD18'">Integrazione per acquisto di beni intraunionali</xsl:when>
      <xsl:when test="$code='TD19'">Integrazione/autofattura per acquisto di beni da soggetti non residenti (art. 64, comma 2, e art. 72, comma 5, del D.Lgs. 10/2026)</xsl:when>
      <xsl:when test="$code='TD20'">Autofattura per regolarizzazione e integrazione delle fatture (ex art. 31, c.11, TU Sanzioni tributarie amministrative e penali o art. 97, comma 5, del D.Lgs. 10/2026)</xsl:when>
      <xsl:when test="$code='TD21'">Autofattura per splafonamento</xsl:when>
      <xsl:when test="$code='TD22'">Estrazione beni da Deposito IVA</xsl:when>
      <xsl:when test="$code='TD23'">Estrazione beni da Deposito IVA con versamento dell'IVA</xsl:when>
      <xsl:when test="$code='TD24'">Fattura differita di cui all'art. 72, comma 4, lett. a), del D.Lgs. 10/2026</xsl:when>
      <xsl:when test="$code='TD25'">Fattura differita di cui all'art. 72, comma 4, lett. b), del D.Lgs. 10/2026</xsl:when>
      <xsl:when test="$code='TD26'">Cessione di beni ammortizzabili e passaggi interni (art. 63 del D.Lgs. 10/2026)</xsl:when>
      <xsl:when test="$code='TD27'">Fattura per autoconsumo o per cessioni gratuite senza rivalsa</xsl:when>
      <xsl:when test="$code='TD28'">Acquisti da San Marino con IVA (fattura cartacea)</xsl:when>
      <xsl:when test="$code='TD29'">Comunicazione per omessa o irregolare fatturazione (art. 31, comma 10, del TU Sanzioni tributarie amministrative e penali)</xsl:when>
    </xsl:choose>
  </xsl:template>
  <xsl:template match="*[local-name()='RegimeFiscale']" mode="description">
    <xsl:variable name="code" select="normalize-space(.)"/>
    <xsl:choose>
      <xsl:when test="$code='RF01'">Ordinario</xsl:when>
      <xsl:when test="$code='RF02'">Contribuenti minimi (art.1, c.96-117, L. 244/07)</xsl:when>
      <xsl:when test="$code='RF04'">Produttori agricoli; attività agricole connesse (Artt. 133 e 135 del D.Lgs. 10/2026)</xsl:when>
      <xsl:when test="$code='RF05'">Vendita sali e tabacchi (art. 139, comma 1, lett. a), del D.Lgs. 10/2026)</xsl:when>
      <xsl:when test="$code='RF06'">Commercio fiammiferi</xsl:when>
      <xsl:when test="$code='RF07'">Editoria (Art. 139, comma 1, lett. b), del D.Lgs. 10/2026)</xsl:when>
      <xsl:when test="$code='RF08'">Telefonia/telecomunicazioni (Art. 139, comma 1, lett. c), del D.Lgs. 10/2026)</xsl:when>
      <xsl:when test="$code='RF09'">Rivendita documenti di viaggio e sosta (Art. 139, comma 1, lett. d), del D.Lgs. 10/2026)</xsl:when>
      <xsl:when test="$code='RF10'">Intrattenimenti, giochi e altre attività (Art. 139, comma 6, del D.Lgs. 10/2026)</xsl:when>
      <xsl:when test="$code='RF11'">Agenzie di viaggio e turismo (Art. 141 del D.Lgs. 10/2026)</xsl:when>
      <xsl:when test="$code='RF12'">Agriturismo (art.5, c.2, L. 413/91)</xsl:when>
      <xsl:when test="$code='RF13'">Vendite a domicilio (art. 39, c. 6 D.Lgs. 33/2025)</xsl:when>
      <xsl:when test="$code='RF14'">Rivendita beni usati, arte e antiquariato (Artt. 143, 147 del D.Lgs. 10/2026)</xsl:when>
      <xsl:when test="$code='RF15'">Agenzie di vendite all'asta beni usati (Art. 148 del D.Lgs. 10/2026)</xsl:when>
      <xsl:when test="$code='RF16'">IVA per cassa P.A. (Art. 24, comma 5, del D.Lgs. 10/2026)</xsl:when>
      <xsl:when test="$code='RF17'">IVA per cassa (Art. 132 del D.Lgs. 10/2026)</xsl:when>
      <xsl:when test="$code='RF18'">Altro</xsl:when>
      <xsl:when test="$code='RF19'">Regime forfetario (Artt. 232-243, D.Lgs. 117/2026)</xsl:when>
      <xsl:when test="$code='RF20'">Regime transfrontaliero di Franchigia IVA (Direttiva UE 2020/285)</xsl:when>
      <xsl:when test="$code='RF21'">Regime forfetario di cui all’art. 86 del Decreto Legislativo n. 117 del 3 luglio 2017</xsl:when>
    </xsl:choose>
  </xsl:template>
  <xsl:template match="*[local-name()='CondizioniPagamento']" mode="description">
    <xsl:variable name="code" select="normalize-space(.)"/>
    <xsl:choose>
      <xsl:when test="$code='TP01'">Pagamento a rate</xsl:when>
      <xsl:when test="$code='TP02'">Pagamento completo</xsl:when>
      <xsl:when test="$code='TP03'">Anticipo</xsl:when>
    </xsl:choose>
  </xsl:template>
  <xsl:template match="*[local-name()='ModalitaPagamento']" mode="description">
    <xsl:variable name="code" select="normalize-space(.)"/>
    <xsl:choose>
      <xsl:when test="$code='MP01'">Contanti</xsl:when>
      <xsl:when test="$code='MP02'">Assegno</xsl:when>
      <xsl:when test="$code='MP03'">Assegno circolare</xsl:when>
      <xsl:when test="$code='MP04'">Contanti presso Tesoreria</xsl:when>
      <xsl:when test="$code='MP05'">Bonifico</xsl:when>
      <xsl:when test="$code='MP06'">Vaglia cambiario</xsl:when>
      <xsl:when test="$code='MP07'">Bollettino bancario</xsl:when>
      <xsl:when test="$code='MP08'">Carta di pagamento</xsl:when>
      <xsl:when test="$code='MP09'">RID</xsl:when>
      <xsl:when test="$code='MP10'">RID utenze</xsl:when>
      <xsl:when test="$code='MP11'">RID veloce</xsl:when>
      <xsl:when test="$code='MP12'">RIBA</xsl:when>
      <xsl:when test="$code='MP13'">MAV</xsl:when>
      <xsl:when test="$code='MP14'">Quietanza erario</xsl:when>
      <xsl:when test="$code='MP15'">Giroconto su conti di contabilità speciale</xsl:when>
      <xsl:when test="$code='MP16'">Domiciliazione bancaria</xsl:when>
      <xsl:when test="$code='MP17'">Domiciliazione postale</xsl:when>
      <xsl:when test="$code='MP18'">Bollettino di c/c postale</xsl:when>
      <xsl:when test="$code='MP19'">SEPA Direct Debit</xsl:when>
      <xsl:when test="$code='MP20'">SEPA Direct Debit CORE</xsl:when>
      <xsl:when test="$code='MP21'">SEPA Direct Debit B2B</xsl:when>
      <xsl:when test="$code='MP22'">Trattenuta su somme già riscosse</xsl:when>
      <xsl:when test="$code='MP23'">PagoPA</xsl:when>
    </xsl:choose>
  </xsl:template>
  <xsl:template match="*[local-name()='Natura']" mode="description">
    <xsl:variable name="code" select="normalize-space(.)"/>
    <xsl:choose>
      <xsl:when test="$code='N1'">Escluse ex art. 29 del D.Lgs. 10/2026</xsl:when>
      <xsl:when test="$code='N2'">Non soggette</xsl:when>
      <xsl:when test="$code='N2.1'">Non soggette ad IVA ai sensi dell’art. 2, comma1, art.15, artt. 17-20, art.22 D.Lgs. 10/2026</xsl:when>
      <xsl:when test="$code='N2.2'">Non soggette - altri casi</xsl:when>
      <xsl:when test="$code='N3'">Non imponibili</xsl:when>
      <xsl:when test="$code='N3.1'">Non imponibili - esportazioni</xsl:when>
      <xsl:when test="$code='N3.2'">Non imponibili - cessioni intraunionali</xsl:when>
      <xsl:when test="$code='N3.3'">Non imponibili - cessioni verso San Marino</xsl:when>
      <xsl:when test="$code='N3.4'">Non imponibili - operazioni assimilate alle cessioni all'esportazione</xsl:when>
      <xsl:when test="$code='N3.5'">Non imponibili - a seguito di dichiarazioni d'intento</xsl:when>
      <xsl:when test="$code='N3.6'">Non imponibili - altre operazioni che non concorrono alla formazione del plafond</xsl:when>
      <xsl:when test="$code='N4'">Esenti</xsl:when>
      <xsl:when test="$code='N5'">Regime del margine / IVA non esposta in fattura</xsl:when>
      <xsl:when test="$code='N6'">Inversione contabile (per le operazioni in reverse charge ovvero nei casi di autofatturazione per acquisti extra UE di servizi ovvero per importazioni di beni nei soli casi previsti)</xsl:when>
      <xsl:when test="$code='N6.1'">Inversione contabile - cessione di rottami e altri materiali di recupero</xsl:when>
      <xsl:when test="$code='N6.2'">Inversione contabile - cessione di oro e argento ai sensi della legge 7/2000 nonché di oreficeria usata ad OPO</xsl:when>
      <xsl:when test="$code='N6.3'">Inversione contabile - subappalto nel settore edile</xsl:when>
      <xsl:when test="$code='N6.4'">Inversione contabile - cessione di fabbricati</xsl:when>
      <xsl:when test="$code='N6.5'">Inversione contabile - cessione di telefoni cellulari</xsl:when>
      <xsl:when test="$code='N6.6'">Inversione contabile - cessione di prodotti elettronici</xsl:when>
      <xsl:when test="$code='N6.7'">Inversione contabile - prestazioni comparto edile e settori connessi</xsl:when>
      <xsl:when test="$code='N6.8'">Inversione contabile - operazioni settore energetico</xsl:when>
      <xsl:when test="$code='N6.9'">Inversione contabile - altri casi</xsl:when>
      <xsl:when test="$code='N7'">IVA assolta in altro Stato UE e regimi OSS/IOSS (prestazione di servizi di telecomunicazioni, tele-radiodiffusione ed elettronici art. 23 e artt. 149-151 del D.Lgs. 10/2026)</xsl:when>
    </xsl:choose>
  </xsl:template>
  <xsl:template match="*[local-name()='TipoCassa']" mode="description">
    <xsl:variable name="code" select="normalize-space(.)"/>
    <xsl:choose>
      <xsl:when test="$code='TC01'">Cassa nazionale previdenza e assistenza avvocati e procuratori legali</xsl:when>
      <xsl:when test="$code='TC02'">Cassa previdenza dottori commercialisti</xsl:when>
      <xsl:when test="$code='TC03'">Cassa previdenza e assistenza geometri</xsl:when>
      <xsl:when test="$code='TC04'">Cassa nazionale previdenza e assistenza ingegneri e architetti liberi professionisti</xsl:when>
      <xsl:when test="$code='TC05'">Cassa nazionale del notariato</xsl:when>
      <xsl:when test="$code='TC06'">Cassa nazionale previdenza e assistenza ragionieri e periti commerciali</xsl:when>
      <xsl:when test="$code='TC07'">Ente nazionale assistenza agenti e rappresentanti di commercio (ENASARCO)</xsl:when>
      <xsl:when test="$code='TC08'">Ente nazionale previdenza e assistenza consulenti del lavoro (ENPACL)</xsl:when>
      <xsl:when test="$code='TC09'">Ente nazionale previdenza e assistenza medici (ENPAM)</xsl:when>
      <xsl:when test="$code='TC10'">Ente nazionale previdenza e assistenza farmacisti (ENPAF)</xsl:when>
      <xsl:when test="$code='TC11'">Ente nazionale previdenza e assistenza veterinari (ENPAV)</xsl:when>
      <xsl:when test="$code='TC12'">Ente nazionale previdenza e assistenza impiegati dell'agricoltura (ENPAIA)</xsl:when>
      <xsl:when test="$code='TC13'">Fondo previdenza impiegati imprese di spedizione e agenzie marittime</xsl:when>
      <xsl:when test="$code='TC14'">Istituto nazionale previdenza giornalisti italiani (INPGI)</xsl:when>
      <xsl:when test="$code='TC15'">Opera nazionale assistenza orfani sanitari italiani (ONAOSI)</xsl:when>
      <xsl:when test="$code='TC16'">Cassa autonoma assistenza integrativa giornalisti italiani (CASAGIT)</xsl:when>
      <xsl:when test="$code='TC17'">Ente previdenza periti industriali e periti industriali laureati (EPPI)</xsl:when>
      <xsl:when test="$code='TC18'">Ente previdenza e assistenza pluricategoriale (EPAP)</xsl:when>
      <xsl:when test="$code='TC19'">Ente nazionale previdenza e assistenza biologi (ENPAB)</xsl:when>
      <xsl:when test="$code='TC20'">Ente nazionale previdenza e assistenza professione infermieristica (ENPAPI)</xsl:when>
      <xsl:when test="$code='TC21'">Ente nazionale previdenza e assistenza psicologi (ENPAP)</xsl:when>
      <xsl:when test="$code='TC22'">INPS</xsl:when>
    </xsl:choose>
  </xsl:template>
  <xsl:template match="*[local-name()='TipoRitenuta']" mode="description">
    <xsl:variable name="code" select="normalize-space(.)"/>
    <xsl:choose>
      <xsl:when test="$code='RT01'">Ritenuta persone fisiche</xsl:when>
      <xsl:when test="$code='RT02'">Ritenuta persone giuridiche</xsl:when>
      <xsl:when test="$code='RT03'">Contributo INPS</xsl:when>
      <xsl:when test="$code='RT04'">Contributo ENASARCO</xsl:when>
      <xsl:when test="$code='RT05'">Contributo ENPAM</xsl:when>
      <xsl:when test="$code='RT06'">Altro contributo previdenziale</xsl:when>
    </xsl:choose>
  </xsl:template>
  <xsl:template match="*[local-name()='EsigibilitaIVA']" mode="description">
    <xsl:variable name="code" select="normalize-space(.)"/>
    <xsl:choose>
      <xsl:when test="$code='I'">IVA ad esigibilità immediata</xsl:when>
      <xsl:when test="$code='D'">IVA ad esigibilità differita</xsl:when>
      <xsl:when test="$code='S'">Scissione dei pagamenti</xsl:when>
    </xsl:choose>
  </xsl:template>
  <xsl:template match="*[local-name()='TipoCessionePrestazione']" mode="description">
    <xsl:variable name="code" select="normalize-space(.)"/>
    <xsl:choose>
      <xsl:when test="$code='SC'">Sconto</xsl:when>
      <xsl:when test="$code='PR'">Premio</xsl:when>
      <xsl:when test="$code='AB'">Abbuono</xsl:when>
      <xsl:when test="$code='AC'">Spesa accessoria</xsl:when>
    </xsl:choose>
  </xsl:template>
  <xsl:template match="*[local-name()='SocioUnico']" mode="description">
    <xsl:variable name="code" select="normalize-space(.)"/>
    <xsl:choose>
      <xsl:when test="$code='SU'">Socio unico</xsl:when>
      <xsl:when test="$code='SM'">Più soci</xsl:when>
    </xsl:choose>
  </xsl:template>
  <xsl:template match="*[local-name()='StatoLiquidazione']" mode="description">
    <xsl:variable name="code" select="normalize-space(.)"/>
    <xsl:choose>
      <xsl:when test="$code='LS'">In liquidazione</xsl:when>
      <xsl:when test="$code='LN'">Non in liquidazione</xsl:when>
    </xsl:choose>
  </xsl:template>
  <xsl:template match="*[local-name()='SoggettoEmittente']" mode="description">
    <xsl:variable name="code" select="normalize-space(.)"/>
    <xsl:choose>
      <xsl:when test="$code='CC'">Cessionario / committente</xsl:when>
      <xsl:when test="$code='TZ'">Terzo</xsl:when>
    </xsl:choose>
  </xsl:template>

  <!-- Labels: a field without one shows the name of its element. -->

  <xsl:template match="*" mode="label">
    <xsl:variable name="name" select="local-name()"/>
    <xsl:choose>
      <xsl:when test="$name='Data' and local-name(..)='DatiVeicoli'">Data di prima immatricolazione o iscrizione</xsl:when>
      <xsl:when test="$name='IdFiscaleIVA'">Partita IVA</xsl:when>
      <xsl:when test="$name='CodiceFiscale'">Codice fiscale</xsl:when>
      <xsl:when test="$name='CodEORI'">Codice EORI</xsl:when>
      <xsl:when test="$name='AlboProfessionale'">Albo professionale</xsl:when>
      <xsl:when test="$name='ProvinciaAlbo'">Provincia dell'albo</xsl:when>
      <xsl:when test="$name='NumeroIscrizioneAlbo'">Numero di iscrizione all'albo</xsl:when>
      <xsl:when test="$name='DataIscrizioneAlbo'">Data di iscrizione all'albo</xsl:when>
      <xsl:when test="$name='RegimeFiscale'">Regime fiscale</xsl:when>
      <xsl:when test="$name='Ufficio'">Ufficio REA</xsl:when>
      <xsl:when test="$name='NumeroREA'">Numero REA</xsl:when>
      <xsl:when test="$name='CapitaleSociale'">Capitale sociale</xsl:when>
      <xsl:when test="$name='SocioUnico'">Soci</xsl:when>
      <xsl:when test="$name='StatoLiquidazione'">Stato di liquidazione</xsl:when>
      <xsl:when test="$name='RiferimentoAmministrazione'">Riferimento amministrazione</xsl:when>
      <xsl:when test="$name='IdTrasmittente'">Trasmittente</xsl:when>
      <xsl:when test="$name='ProgressivoInvio'">Progressivo di invio</xsl:when>
      <xsl:when test="$name='FormatoTrasmissione'">Formato di trasmissione</xsl:when>
      <xsl:when test="$name='CodiceDestinatario'">Codice destinatario</xsl:when>
      <xsl:when test="$name='PECDestinatario'">PEC del destinatario</xsl:when>
      <xsl:when test="$name='SoggettoEmittente'">Soggetto emittente</xsl:when>
      <xsl:when test="$name='DatiRitenuta'">Ritenuta</xsl:when>
      <xsl:when test="$name='TipoRitenuta'">Tipo</xsl:when>
      <xsl:when test="$name='ImportoRitenuta'">Importo della ritenuta</xsl:when>
      <xsl:when test="$name='AliquotaRitenuta'">Aliquota della ritenuta</xsl:when>
      <xsl:when test="$name='CausalePagamento'">Causale del pagamento (modello CU)</xsl:when>
      <xsl:when test="$name='DatiBollo'">Bollo</xsl:when>
      <xsl:when test="$name='BolloVirtuale'">Bollo virtuale</xsl:when>
      <xsl:when test="$name='ImportoBollo'">Importo del bollo</xsl:when>
      <xsl:when test="$name='DatiCassaPrevidenziale'">Cassa previdenziale</xsl:when>
      <xsl:when test="$name='TipoCassa'">Tipo</xsl:when>
      <xsl:when test="$name='AlCassa'">Aliquota del contributo</xsl:when>
      <xsl:when test="$name='ImportoContributoCassa'">Importo del contributo</xsl:when>
      <xsl:when test="$name='ImponibileCassa'">Imponibile del contributo</xsl:when>
      <xsl:when test="$name='AliquotaIVA'">Aliquota IVA</xsl:when>
      <xsl:when test="$name='Ritenuta'">Soggetto a ritenuta</xsl:when>
      <xsl:when test="$name='Natura'">Natura IVA</xsl:when>
      <xsl:when test="$name='Art73'">Emesso ai sensi dell'art. 91 del D.Lgs. 10/2026 (ex art. 73 DPR 633/72)</xsl:when>
      <xsl:when test="$name='DatiOrdineAcquisto'">Ordine di acquisto</xsl:when>
      <xsl:when test="$name='DatiContratto'">Contratto</xsl:when>
      <xsl:when test="$name='DatiConvenzione'">Convenzione</xsl:when>
      <xsl:when test="$name='DatiRicezione'">Ricezione</xsl:when>
      <xsl:when test="$name='DatiFattureCollegate'">Fattura collegata</xsl:when>
      <xsl:when test="$name='DatiSAL'">Stato di avanzamento lavori</xsl:when>
      <xsl:when test="$name='DatiDDT'">Documento di trasporto (DDT)</xsl:when>
      <xsl:when test="$name='FatturaPrincipale'">Fattura principale</xsl:when>
      <xsl:when test="$name='DatiFatturaRettificata'">Fattura rettificata</xsl:when>
      <xsl:when test="$name='NumItem'">Voce</xsl:when>
      <xsl:when test="$name='CodiceCommessaConvenzione'">Commessa o convenzione</xsl:when>
      <xsl:when test="$name='CodiceCUP'">CUP</xsl:when>
      <xsl:when test="$name='CodiceCIG'">CIG</xsl:when>
      <xsl:when test="$name='RiferimentoFase'">Fase</xsl:when>
      <xsl:when test="$name='ElementiRettificati'">Elementi rettificati</xsl:when>
      <xsl:when test="$name='NumeroLicenzaGuida'">Numero della licenza di guida</xsl:when>
      <xsl:when test="$name='MezzoTrasporto'">Mezzo di trasporto</xsl:when>
      <xsl:when test="$name='CausaleTrasporto'">Causale del trasporto</xsl:when>
      <xsl:when test="$name='NumeroColli'">Numero di colli</xsl:when>
      <xsl:when test="$name='UnitaMisuraPeso'">Unità di misura del peso</xsl:when>
      <xsl:when test="$name='PesoLordo'">Peso lordo</xsl:when>
      <xsl:when test="$name='PesoNetto'">Peso netto</xsl:when>
      <xsl:when test="$name='DataOraRitiro'">Data e ora del ritiro</xsl:when>
      <xsl:when test="$name='DataInizioTrasporto'">Data di inizio del trasporto</xsl:when>
      <xsl:when test="$name='TipoResa'">Termine di resa (Incoterms)</xsl:when>
      <xsl:when test="$name='IndirizzoResa'">Indirizzo di resa</xsl:when>
      <xsl:when test="$name='DataOraConsegna'">Data e ora della consegna</xsl:when>
      <xsl:when test="$name='TotalePercorso'">Totale percorso (km o ore)</xsl:when>
      <xsl:when test="$name='TipoCessionePrestazione'">Tipo di cessione o prestazione</xsl:when>
      <xsl:when test="$name='DataInizioPeriodo'">Inizio del periodo</xsl:when>
      <xsl:when test="$name='DataFinePeriodo'">Fine del periodo</xsl:when>
      <xsl:when test="$name='TipoDato'">Tipo di dato</xsl:when>
      <xsl:when test="$name='RiferimentoTesto'">Testo</xsl:when>
      <xsl:when test="$name='RiferimentoNumero'">Numero</xsl:when>
      <xsl:when test="$name='RiferimentoData'">Data</xsl:when>
      <xsl:when test="$name='SpeseAccessorie'">Spese accessorie</xsl:when>
      <xsl:when test="$name='RiferimentoNormativo'">Riferimento normativo</xsl:when>
      <xsl:when test="$name='DataRiferimentoTerminiPagamento'">Termini di pagamento dal</xsl:when>
      <xsl:when test="$name='GiorniTerminiPagamento'">Giorni per il pagamento</xsl:when>
      <xsl:when test="$name='CodUfficioPostale'">Ufficio postale</xsl:when>
      <xsl:when test="$name='CognomeQuietanzante'">Cognome del quietanzante</xsl:when>
      <xsl:when test="$name='NomeQuietanzante'">Nome del quietanzante</xsl:when>
      <xsl:when test="$name='CFQuietanzante'">Codice fiscale del quietanzante</xsl:when>
      <xsl:when test="$name='TitoloQuietanzante'">Titolo del quietanzante</xsl:when>
      <xsl:when test="$name='IstitutoFinanziario'">Istituto finanziario</xsl:when>
      <xsl:when test="$name='ScontoPagamentoAnticipato'">Sconto per pagamento anticipato</xsl:when>
      <xsl:when test="$name='DataLimitePagamentoAnticipato'">Data limite per il pagamento anticipato</xsl:when>
      <xsl:when test="$name='PenalitaPagamentiRitardati'">Penalità per pagamento ritardato</xsl:when>
      <xsl:when test="$name='DataDecorrenzaPenale'">Decorrenza della penale</xsl:when>
      <xsl:when test="$name='CodicePagamento'">Codice del pagamento</xsl:when>
      <xsl:when test="$name='AlgoritmoCompressione'">Compressione</xsl:when>
      <xsl:otherwise><xsl:value-of select="$name"/></xsl:otherwise>
    </xsl:choose>
  </xsl:template>

  <!-- Appearance: no external resource, on screen and on A4 paper. The page has
       no DOCTYPE, so tables are told to inherit the font. -->
  <xsl:template name="style">
    <style>
@page { size: A4; margin: 12mm 12mm 16mm; @bottom-right { content: counter(page) " / " counter(pages); font: 10px Arial, sans-serif; color: #5a6470 } }
html { background: #fff; color: #1c1f23 }
body { margin: 0; font: 13px/1.45 "Segoe UI", "Helvetica Neue", Arial, sans-serif }
.fattura { box-sizing: border-box; max-width: 210mm; margin: 0 auto; padding: 12mm; overflow-wrap: break-word }
h1, h2, h3, p, dl, dd { margin: 0 }
h1 { font-size: 20px; line-height: 1.25 }
h2 { margin-bottom: 5px; padding-bottom: 3px; border-bottom: 1px solid #b9c0c8; font-size: 12px; color: #48525e }
h3 { margin: 7px 0 1px; font-size: 13px }
section { margin-top: 18px; overflow-x: auto }
.testata { padding-bottom: 10px; border-bottom: 2px solid #1c1f23 }
.estremi { margin-top: 3px; font-size: 16px }
.parti, .gruppi { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 0 28px }
.nome { font-size: 15px; font-weight: 600 }
.riga { display: block }
dt { display: inline; color: #5a6470 }
dd { display: inline }
.nota { font-size: 12px }
.etichetta { color: #5a6470 }
table { width: 100%; border-collapse: collapse; font: inherit; color: inherit }
thead { display: table-header-group }
th, td { padding: 4px 6px; text-align: left; vertical-align: top }
th { border-bottom: 1px solid #b9c0c8; font-weight: 600; font-size: 12px; vertical-align: bottom }
td { border-bottom: 1px solid #e3e6ea }
th:first-child, td:first-child { padding-left: 0 }
th:last-child, td:last-child { padding-right: 0 }
.num { text-align: right; font-variant-numeric: tabular-nums }
td.num, .data, .codici div { white-space: nowrap }
.descrizione { width: 45% }
.iban { font-variant-numeric: tabular-nums; white-space: nowrap }
.altri-dati { margin-top: 3px; padding-left: 8px; border-left: 2px solid #e3e6ea }
.totali { text-align: right }
.totale { margin-top: 5px; font-size: 16px; font-weight: 600 }
.totale dt { color: inherit }
@media (max-width: 560px) {
  .fattura { padding: 12px }
  .parti, .gruppi { grid-template-columns: minmax(0, 1fr) }
}
@media print {
  .fattura { max-width: none; padding: 0 }
  .fattura + .fattura { break-before: page }
  section { overflow: visible }
  h1, h2, h3 { break-after: avoid }
  tr, .totali, .parti > section, .gruppi > div { break-inside: avoid }
}
    </style>
  </xsl:template>

